# Examples

| Contract | Value |
| --- | --- |
| Ownership | Example applications over the public facade, each its own `cargo incular` app. |
| Support | Development examples; each runs on desktop, and on Android, iOS and the web where its features build. |
| API class | application; not published, so no public API. |

Every example is its own app, made the way `cargo incular init` makes one: a
package named `incular-<example>-example` with an `Incular.toml` beside its
`Cargo.toml`, and a binary named after the example. The directory also holds
`main.rs`, a `tests/simulations.rs` scenario and a `tests/example_tests.rs`
contract test. Run one with Cargo, or with `cargo incular` to reach phones,
simulators and the browser too:

```text
cargo run -p incular-counter-example
cargo incular run android -p incular-counter-example
cd examples/counter && cargo incular run ios
cargo incular run web -p incular-counter-example
```

`hot_reload` is the example for live patching. Run it with `cargo incular
hot-run` and edit `hot_reload/main.rs` while the window is open:

```text
cargo incular hot-run -p incular-hot-reload-example
```

Every example has the same features: `desktop` and `material` by default, and
`mobile`, `web`, `controls` and `hot-reload` to turn on. `devtools_playground`
also has `devtools`.

The examples share one look: neutral surfaces, hairline borders and one blue
accent, in light and dark. Most of them take it from [`ui`](ui/mod.rs), a
Material theme with a few helpers for pages, cards and text, which they mount
with `#[path = "../ui/mod.rs"] mod ui;`. Copy `ui/` along with an example to
start your own app from it. `widget_basics`, `flutter_widgets_gallery`,
`workbench` and `core_defaults` also build without Material and take the same
look from [`ui/plain.rs`](ui/plain.rs). `studio`, `issue_tracker`, `controls_gallery`,
`charts`, `counter`, `data_grid`, `hot_reload` and `snake` bring their own colors. None of this
changes framework defaults.

The examples follow the system's light or dark mode. Set
`INCULAR_EXAMPLE_THEME` to `light` or `dark` to choose one, for example for a
screenshot:

```text
INCULAR_EXAMPLE_THEME=dark cargo run -p incular-layout-gallery-example
```

`counter` always follows the system, `hot_reload` is always light and `snake`
always dark. `studio` starts dark and switches with Ctrl+Shift+L.

The API-focused examples demonstrate both construction styles:

- `core_defaults` uses `Container::new()` with fluent setters alongside
  `Container::builder()` and explicit defaults.
- `widget_basics` shows a generic `Container` child containing `Text`, a
  feature-gated Controls button, and a feature-gated Material action surface.
- `charts` shows line, area, bar and scatter charts; two of them share a
  controller, and one draws a million points.
- `app_icon` shows a number on the app's icon, opens the links of its shortcuts,
  and asks the store for its review prompt.
- `private_screen` hides its window from screenshots and recordings while it
  shows a card number.
- `counter` builds its button from Material, from Incular's own controls, or
  from a plain gesture detector, depending on the enabled features.

The facade exposes optional imports through `incular::controls_prelude` and
`incular::material_prelude`; both are available only when their corresponding
features are enabled. Generic children are ordinary `Widget` values, so a
builder can accept `Text`, controls, and Material components through
`Into<Widget>`.

The newer visual integration galleries are:

- `canvas_layers` — direct `Canvas` commands, clips, transforms, generated
  images, paths, gradients, and a retained `CustomPaint` boundary.
- `data_grid` — a hundred thousand orders in a `DataGrid`, with sorting,
  resizing, a frozen column, range selection and editing in place.
- `svg` — SVG files at several sizes, in the colors of the app, and with
  gradients, a clip and a mask.
- `list_jump` — a hundred thousand messages of different heights. An
  `ItemScrollController` goes to any of them and shows which are on screen.
- `masonry` — ten thousand notes of different lengths in a `GridView` with
  `.masonry()`, whose columns follow the width of the window.
- `markdown` — an answer in Markdown that streams in piece by piece, with a
  background of its own behind code.
- `external_texture` — a wgpu render pass on the renderer's own device, and YUV
  frames from CPU memory, shown by `Texture` widgets that can be frozen. It
  turns on `dx12`, so that the Windows renderer uses wgpu.
- `camera` — the device's camera on every system: preview, photos, zoom and the
  light. It asks for the camera when it is turned on.
- `codec` — a drawn film and a tone through every codec of the system and back,
  with what came of it. It needs no permission.
- `location` — where the device is and how exact that is, and how far it goes on a
  walk, on every system.
- `screen_capture` — a live view of what the user chooses to capture, screenshots,
  and a button for each display where the app may name one.
- `updater` — looks for a new version, shows the download, restarts into it
  and can go back. Only an installed package has something to update.
- `sound_lab` — records from the microphone, plays the recording,
  and makes a tone whose pitch a slider changes while it sounds.
- `share` — a link, and a drawing that is only in memory, for the system's share
  sheet.
- `network` — how the device is connected, and a query that loads again by itself
  when the network is back.
- `video` — a network video in the system's player on Android, iOS and macOS,
  with a seek bar and a full screen that Android's Back leaves first.
- `background` — a task that runs every 15 minutes, on phones also after the app
  has closed, and an upload that goes on when the user turns to another app.
- `notifications` — a tea timer whose notification comes now or in ten seconds,
  with a button, on every system. Run it with `cargo incular run`: macOS shows
  notifications only of an app bundle.
- `screen_and_haptics` — keeps the screen on until you let it turn off, and plays
  each haptic effect, which takes a phone or a Mac's trackpad.
- `responsive_layout` — constraints, insets, alignment, wrapping, fractional
  sizing, aspect-ratio sizing, and tables. Resize the native window to inspect
  the resulting layout.
- `semantics_gallery` — headings, labelled/decorative images, enabled and
  disabled toggles, text field/area selection, list metadata, merged/excluded
  semantics, and a blocked modal region. It prints the retained semantics tree
  and diagnostics before opening its window.

Additional visual subsystem exercises:

- `dock`: a small editor whose panes dock. Drag tabs to reorder, split and
  tear off into windows, and save and restore the layout as text.
- `gesture_gallery`: retained tap/pan input with touchscreen multi-pointer
  scale feedback.
- `interaction_complete`: nested horizontal/vertical gesture-arena claims,
  compatible scale, `IgnorePointer`, `AbsorbPointer`, and the automatic
  window-local retained pointer-capture lifecycle.
- `navigation_showcase`: navigator stack, fade/slide route presentation,
  dialogs, bottom sheets, and modal overlay layers.

Additional visual feature demos:

- `cargo run -p incular-snake-example` — the Ply Snake example ported to
  native Incular, steered with the arrow keys, WASD or a swipe. Space or a
  tap restarts. See `snake/README.md` for gameplay and deterministic captures.
- `cargo run -p incular-layout-gallery-example` — retained wrapping,
  tables, stacks, fractional sizing, aspect ratios, baselines, constraints,
  and visibility.
- `cargo run -p incular-layout-complete-example` — LimitedBox,
  OverflowBox, flex parent data, positioned/indexed stacks, affine fitting,
  and constraint-driven LayoutBuilder output.
- `cargo run -p incular-slivers-example` — a pinned `SliverAppBar`, a
  second persistent header, and lazy sliver grid content.
- `cargo run -p incular-tree-view-example` — two trees that exchange files by
  dragging or with Alt and the arrow keys, a folder that loads when it opens,
  and 100,000 rows.
- `cargo run -p incular-scrolling-complete-example` — nested wheel boundary
  transfer, variable-height lazy rows, and the composable scroll-policy API.
- `cargo run -p incular-async-runtime-example` — Tokio timers,
  component-scoped cancellation, Tokio `spawn_blocking`, UI-thread signal
  completion, and direct Tokio-handle access without networking.
- `cargo run -p incular-forms-example` — a sign-up form derived from a
  struct, with a check that asks a server and focus on the first error.
- `cargo run -p incular-reactive-example` — no-`cx` `Memo`, owner-mounted
  `Effect`, and explicitly dispatched `Action` primitives.
- `cargo run -p incular-environment-example` — typed logical viewport/DPI,
  scale, locale/direction, and runtime-resolved SafeArea padding.
- `cargo run -p incular-undecorated-window-example` — a borderless native
  window created by setting `WindowOptions::decorations` to `false`.
- `cargo run -p incular-localization-example` — texts from
  `translations!` with plurals, ICU4X parent-locale fallback, script
  directionality, and localized number/date formatting.
- `cargo run -p incular-multi-window-example` — one application with
  independently retained native windows sharing a Signal, Tokio runtime, and
  GPU device; the inspector shows its own logical metrics and DPI.
- `cargo run -p incular-routes-example` — an enum of routes with checked paths,
  an `AppRouter` for their pages, a side bar that follows it, and a page for
  broken links. In a browser the route is in the address.
- `cargo run -p incular-secrets-example` — a login token in the system's own
  store for secrets, there again after a restart, and a check of that store.
- `cargo run -p incular-restoration-example` — opt-in, versioned session
  restoration for a counter, editor selection, scroll position, navigator
  stack, and a stable auxiliary inspector window. It prints the development
  snapshot path; close and relaunch to verify reconstruction, or use Reset to
  start a clean next session.

- `cargo run -p incular-devtools-playground-example --features devtools` — one
  app that exercises every part of Incular DevTools: continuous animation for
  FPS and animation speed, jank / rebuild-storm / repaint-only toggles, editable
  widgets keyed `edit-*`, named editable signals, layout, scroll, text and
  semantics pages. Start it with `INCULAR_DEVTOOLS=1` or `--devtools`;
  `INCULAR_PLAYGROUND_SECTION=jank` opens a page directly.

## Example QA

Each example owns a deterministic QA contract in `tests/simulations.rs` and a
contract test in `tests/example_tests.rs`. The shared harness exercises the normalized
pointer, keyboard, scroll, semantic-click, and application-frame capture paths
without using the host mouse, keyboard, or desktop capture APIs.

Run one simulation and save its two application-frame captures:

```text
$env:INCULAR_EXAMPLE_SIMULATION=1
$env:INCULAR_EXAMPLE_SIMULATION_EXIT=1
cargo run -p incular-counter-example
```

Captures are written below `target/example-review/screenshots/<example>/` as
portable PPM files. Set `INCULAR_EXAMPLE_SCREENSHOT_DIR` to choose another
output directory. The exit flag is intended for CI/review batches; omit it to
leave the example open after the simulation completes.

The contract tests run in the `incular-tests` suite. Run one example's with:

```text
cargo test -p incular-tests --test suite -- examples::counter --test-threads=1
```
