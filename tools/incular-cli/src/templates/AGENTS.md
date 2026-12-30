# Agent guide

An app built with [Incular](https://github.com/FabortLabs/incular), a retained
Rust UI framework. Widgets and layout follow Flutter's names and rules; the
code is plain Rust, with one macro (`widgets!`) and no `StatefulWidget`.

## Layout

- `src/main.rs`: creates the state, builds the `Application`, calls `incular::run`.
- `Incular.toml`: app name, id, version, Android and iOS settings.
- `src/ui/`: components copied in by `cargo incular add`; edit them freely.
- `target/incular/`: generated native projects. Never edit; change `Incular.toml`.

## Commands

```sh
cargo incular api                 # signatures for most screens: read this first
cargo check                       # fastest feedback
cargo test                        # headless UI tests, no window needed
cargo incular run                 # opens a window and blocks until it closes
cargo incular run android --screenshot shot.png  # or ios: save a picture, then stop
cargo incular search dialog       # look here before writing a component
cargo incular view button         # its example and source
cargo incular add button          # copy it into src/ui
cargo incular doctor              # what each platform still needs
```

## Patterns

A component is a function that returns a `Widget`. State is a `Signal`:
`local` keeps one with the widget, and shared state is made outside the build
closure. `get()` subscribes the closest builder; `watch` rebuilds only itself.

```rust
use incular::material_prelude::*;

fn counter(count: &Signal<u32>) -> Widget {
    Column::new(widgets![
        count.watch(|n| Text::new(format!("Count: {n}"))),
        FilledButton::new("Add").on_pressed(count.update_with(|n| *n += 1)),
    ])
    .spacing(12.0)
    .into()
}

#[test]
fn add_button_counts() {
    let count = Signal::new(0);
    let state = count.clone();
    let mut app = Application::new(move |_cx| MaterialApp::new(counter(&state)).into()).unwrap();
    // Simulated input waits for the app, so send it from another thread.
    let simulation = app.simulation();
    let click = std::thread::spawn(move || simulation.click("Add"));
    while !click.is_finished() {
        app.process_simulation_requests();
    }
    click.join().unwrap().unwrap();
    assert_eq!(count.get_untracked(), 1);
}
```

- Derived values: `incular::reactive::Memo`. Async work: `incular::reactive::Action`,
  or `cx.spawn_into`. Never block the UI thread.
- Long lists: `ListView::builder(count, |index| ...)`.
- `widgets![a, "text", ..rows, ..option]` holds children of any type.

## Common mistakes

- `MissingDirectionality`: the root needs a `Directionality` or a `MaterialApp`.
- `UnboundedFlex`: no `Expanded` along the scroll axis of a scroll view.
- A `Signal` made inside a build starts over on every rebuild.
- Write signals in callbacks, effects and actions, never while building.
- `watch`, `set_to`, `update_with` and `setter` borrow the signal; any other
  `move` closure needs its own clone.
- `Builder` closures return a `Widget`: end them with `.into()`. Leave it out in
  `widgets!`, `local` and `watch`; for branches of two types write
  `Widget::from(..)`.
- A function that takes `cx` needs `use incular::widgets::BuildContext;`.
- Import `material_prelude` or `controls_prelude`, not both. Each includes
  `prelude`.

## Reference

Read one page, not the whole site: `https://fabortlabs.github.io/incular/llms.txt`
lists the pages, and each has a Markdown version, such as
`https://fabortlabs.github.io/incular/docs/api/state/signal.md`.
