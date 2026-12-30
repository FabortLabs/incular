# Agent guide

An app built with [Incular](https://github.com/FabortLabs/incular), a retained
Rust UI framework. Widgets and layout follow Flutter's names and rules; the
code is plain Rust, with hardly a macro and no `StatefulWidget`.

## Layout

- `src/main.rs`: creates the state, builds the `Application`, calls `incular::run`.
- `Incular.toml`: app name, id, version, Android and iOS settings.
- `assets/`: pictures, fonts and data; all of it ships with the app. Show one with
  `ProviderImage::new(AssetImage::new(asset!("assets/logo.png")))`, `2.0x/logo.png`
  beside it for dense screens. A font also needs a line under `[fonts]` in
  `Incular.toml`: `Inter = "assets/fonts/Inter.ttf"`.
- `src/ui/`: components copied in by `cargo incular add`; edit them freely.
- `target/incular/`: generated native projects. Never edit; change `Incular.toml`.

## Commands

```sh
cargo check                       # fastest feedback
cargo test                        # headless UI tests, no window needed
cargo incular run                 # opens a window and blocks until it closes
cargo incular run android --screenshot shot.png  # or ios, web: save a picture and log, then stop
cargo incular search dialog       # look here before writing a component
cargo incular view button         # its example and source
cargo incular add button          # copy it into src/ui
cargo incular doctor              # what each platform still needs
```

## Patterns

A component is a function that returns a `Widget`. State is a `Signal` made
outside the build closure; reading it with `get()` subscribes the closest
builder, so a `Builder` keeps a rebuild small.

```rust
use incular::controls_prelude::PrimaryButton;
use incular::prelude::*;

fn counter(count: &Signal<u32>) -> Widget {
    let (shown, clicked) = (count.clone(), count.clone());
    let children: Vec<Widget> = vec![
        Builder::new(move |_cx| Text::new(format!("Count: {}", shown.get())).into()).into(),
        PrimaryButton::new("Add")
            .on_click(move || clicked.update(|n| *n += 1))
            .into(),
    ];
    Column::new(children).spacing(12.0).into()
}

#[test]
fn add_button_counts() {
    let count = Signal::new(0);
    let state = count.clone();
    let mut app = Application::new(move |_cx| {
        Directionality::new(TextDirection::Ltr, counter(&state)).into()
    })
    .unwrap();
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
- Material: wrap the root in `MaterialApp` from `incular::material_prelude`.

## Common mistakes

- `MissingDirectionality`: the root needs a `Directionality` or a `MaterialApp`.
- `UnboundedFlex`: no `Expanded` along the scroll axis of a scroll view.
- A `Signal` made inside a build starts over on every rebuild.
- Write signals in callbacks, effects and actions, never while building.
- Builders run many times: clone a signal before each `move` closure that uses it.
- Children of different types need `.into()` and a `Vec<Widget>`.
- `controls_prelude` and `material_prelude` share names such as `IconButton`:
  glob-import only one.

## Reference

Read one page, not the whole site: `https://fabortlabs.github.io/incular/llms.txt`
lists the pages, and each has a Markdown version, such as
`https://fabortlabs.github.io/incular/docs/api/state/signal.md`.
