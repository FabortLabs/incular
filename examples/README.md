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
contract test. Run one with Cargo, or with `cargo incular` to reach phones and
simulators too:

```text
cargo run -p incular-counter-example
cargo incular run android -p incular-counter-example
cd examples/counter && cargo incular run ios
```

`hot_reload` is the example for live patching. Run it with `cargo incular
hot-run` and edit `hot_reload/main.rs` while the window is open:

```text
cargo incular hot-run -p incular-hot-reload-example
```

Every example has the same features: `desktop` and `material` by default, and
`mobile`, `web`, `controls` and `hot-reload` to turn on. `devtools_playground`
also has `devtools`.

Each example owns its visual styling in its own source. The galleries use
different warm light, ocean, green, plum, and charcoal palettes so they have
individual identities. Color, gradient, and opacity demonstrations retain
their illustrative swatches. These choices do not change framework defaults.

The API-focused examples demonstrate both construction styles:

- `core_defaults` uses `Container::new()` with fluent setters alongside
  `Container::builder()` and explicit defaults.
- `widget_basics` shows a generic `Container` child containing `Text`, a
  feature-gated Controls button, and a feature-gated Material action surface.
- `counter` keeps its increment surface compact: the raw Material hit target
  has a transparent interaction layer, while the visible child owns its color
  and padding without an extra border or focus ring.

The facade exposes optional imports through `incular::controls_prelude` and
`incular::material_prelude`; both are available only when their corresponding
features are enabled. Generic children are ordinary `Widget` values, so a
builder can accept `Text`, controls, and Material components through
`Into<Widget>`.

The newer visual integration galleries are:

- `canvas_layers` — direct `Canvas` commands, clips, transforms, generated
  images, paths, gradients, and a retained `CustomPaint` boundary.
- `external_texture` — a wgpu render pass on the renderer's own device, shown
  by a `Texture` widget that can be frozen. It turns on `dx12`, so that the
  Windows renderer uses wgpu.
- `responsive_layout` — constraints, insets, alignment, wrapping, fractional
  sizing, aspect-ratio sizing, and tables. Resize the native window to inspect
  the resulting layout.
- `semantics_gallery` — headings, labelled/decorative images, enabled and
  disabled toggles, text field/area selection, list metadata, merged/excluded
  semantics, and a blocked modal region. It prints the retained semantics tree
  and diagnostics before opening its window.

Additional visual subsystem exercises:

- `gesture_gallery`: retained tap/pan input with touchscreen multi-pointer
  scale feedback.
- `interaction_complete`: nested horizontal/vertical gesture-arena claims,
  compatible scale, `IgnorePointer`, `AbsorbPointer`, and the automatic
  window-local retained pointer-capture lifecycle.
- `navigation_showcase`: navigator stack, fade/slide route presentation,
  dialogs, bottom sheets, and modal overlay layers.

Additional visual feature demos:

- `cargo run -p incular-snake-example` — the Ply Snake example ported to
  native Incular, with arrow/WASD steering, a rainbow body, score, and Space
  to restart. See `snake/README.md` for gameplay and deterministic captures.
- `cargo run -p incular-layout-gallery-example` — retained wrapping,
  tables, stacks, fractional sizing, aspect ratios, baselines, constraints,
  and visibility.
- `cargo run -p incular-layout-complete-example` — LimitedBox,
  OverflowBox, flex parent data, positioned/indexed stacks, affine fitting,
  and constraint-driven LayoutBuilder output.
- `cargo run -p incular-slivers-example` — a pinned `SliverAppBar`, a
  second persistent header, and lazy sliver grid content.
- `cargo run -p incular-scrolling-complete-example` — nested wheel boundary
  transfer, variable-height lazy rows, and the composable scroll-policy API.
- `cargo run -p incular-async-runtime-example` — Tokio timers,
  component-scoped cancellation, Tokio `spawn_blocking`, UI-thread signal
  completion, and direct Tokio-handle access without networking.
- `cargo run -p incular-reactive-example` — no-`cx` `Memo`, owner-mounted
  `Effect`, and explicitly dispatched `Action` primitives.
- `cargo run -p incular-environment-example` — typed logical viewport/DPI,
  scale, locale/direction, and runtime-resolved SafeArea padding.
- `cargo run -p incular-undecorated-window-example` — a borderless native
  window created by setting `WindowOptions::decorations` to `false`.
- `cargo run -p incular-localization-example` — ICU4X parent-locale
  fallback, catalog selection, script directionality, and localized number/date
  formatting.
- `cargo run -p incular-multi-window-example` — one application with
  independently retained native windows sharing a Signal, Tokio runtime, and
  GPU device; the inspector shows its own logical metrics and DPI.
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
