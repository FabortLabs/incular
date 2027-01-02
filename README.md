# Incular

[![Build](https://github.com/FabortLabs/incular/actions/workflows/build.yml/badge.svg)](https://github.com/FabortLabs/incular/actions/workflows/build.yml)
[![crates.io](https://img.shields.io/crates/v/incular.svg)](https://crates.io/crates/incular)
[![docs.rs](https://img.shields.io/docsrs/incular)](https://docs.rs/incular)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

**Build native desktop apps in Rust with a declarative, retained UI framework.**

Incular combines composable widgets, reactive state, and a retained rendering pipeline. Describe your interface in Rust, connect it to application state, and let Incular update and render the parts that change. Its shared Winit host and WGPU renderer run on Windows, Linux, and macOS, with experimental browser, Android, and iOS hosts.

Ready-made components and icons are in [Incular UI](https://github.com/FabortLabs/incular-registry): [browse and try them](https://fabortlabs.github.io/incular-registry/) in the browser, then [copy the ones you want](#components-and-icons) into your app.

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/hero_dark.png"><img src=".github/readme/hero.png" alt="Incular example apps: an issue tracker in front of a code editor and a Material 3 gallery, which also runs at the width of a phone" width="100%"></picture>
</p>

## Try it

You need Rust **1.99 or newer** (`rustup update stable`) and a desktop with a working GPU driver. Set up your platform first:

<details>
<summary><b>Linux:</b> install these packages first</summary>

On Ubuntu or Debian:

```sh
sudo apt-get install -y build-essential pkg-config libfontconfig1-dev libx11-dev libxi-dev \
  libxrandr-dev libxcursor-dev libxinerama-dev libxkbcommon-dev libwayland-dev libudev-dev libdbus-1-dev
```

Incular draws through Vulkan on Linux. If a window fails to open with no GPU adapter, install your distribution's Vulkan driver (`mesa-vulkan-drivers` on Ubuntu, which also provides a software renderer for VMs and CI).
</details>

<details>
<summary><b>Windows:</b> use the MSVC toolchain</summary>

Install Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK, then run `cargo` from a terminal where the MSVC linker is available.
</details>

<details>
<summary><b>macOS:</b> install the command-line tools</summary>

Run `xcode-select --install`, then use the Rust toolchain for your Mac's architecture.
</details>

Then clone the repository and run an example:

```sh
git clone https://github.com/FabortLabs/incular.git
cd incular
cargo run -p incular-counter-example
```

<img src=".github/readme/counter.gif" alt="The counter example: clicking Increment raises the count" width="440">

The first build compiles the whole framework and takes a few minutes. After that, every example starts in seconds.

## See what it can do

Every example is one command away, and every picture here is one of them running. A few to start with:

<picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/issue_tracker_dark.png"><img src=".github/readme/issue_tracker.png" alt="The issue tracker: a sidebar, a list of issues with status, priority and assignee, and the details of the selected one" width="100%"></picture>

**Issue tracker:** 1,000 issues with filters, search, pages of 100 rows and notes you can edit.<br>
`cargo run -p incular-issue-tracker-example`

<picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/studio_dark.png"><img src=".github/readme/studio.png" alt="The studio: a file tree, an editor with syntax colors, an inspector with an outline and a panel with problems" width="100%"></picture>

**Studio:** a small code editor that opens its own source, with tabs, resizable panes, a command palette and right-to-left text.<br>
`cargo run -p incular-studio-example`

<table>
  <tr>
    <td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/material_gallery_dark.png"><img src=".github/readme/material_gallery.png" alt="The Material gallery: buttons, selection controls, chips, text fields and progress" width="100%"></picture><br><b>Material gallery:</b> Material 3 buttons, chips, text fields, menus and navigation.<br><code>cargo run -p incular-material-gallery-example</code></td>
    <td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/layout_gallery_dark.png"><img src=".github/readme/layout_gallery.png" alt="The layout gallery: wrapping tags, a table, a stack and an aspect ratio" width="100%"></picture><br><b>Layout gallery:</b> wrapping, tables, stacks, fractional sizing, and aspect ratios.<br><code>cargo run -p incular-layout-gallery-example</code></td>
  </tr>
  <tr>
    <td><img src=".github/readme/controls.gif" alt="Clicking a button, typing into a text field, changing a checkbox and a radio button, and switching the controls gallery to its dark theme" width="100%"><br><b>Controls gallery:</b> themed buttons, text input, tabs, sliders, and toasts, without Material.<br><code>cargo run -p incular-controls-gallery-example</code></td>
    <td><img src=".github/readme/snake.gif" alt="Playing the snake example" width="100%"><br><b>Snake:</b> a small game with keyboard input, a timer, and canvas drawing. Steer with the arrow keys.<br><code>cargo run -p incular-snake-example</code></td>
  </tr>
</table>

There are 40 more, from text editing and slivers to restoration and multi-window apps, in the [example gallery](examples/README.md).

## Hot reload

Edit your UI while the app runs. Incular swaps the new code into the running process and rebuilds every window in place, so signals, scroll positions, focus, and text input keep their values.

<img src=".github/readme/hot_reload.gif" alt="Saving edits to examples/hot_reload/main.rs changes the color and the texts of the running window while the click count stays" width="480">

Hot reload is driven by the [Dioxus CLI](https://dioxuslabs.com/learn/0.7/getting_started/). Install it and [`cargo incular`](#cargo-incular) once:

```sh
cargo install dioxus-cli --locked
cargo install --git https://github.com/FabortLabs/incular incular-cli
```

Then run the bundled example:

```sh
cargo incular hot-run -p incular-hot-reload-example
```

`cargo incular hot-run` serves the app with `dx serve --hot-patch` for your platform. Without the tool, name the platform yourself (`--linux`, `--macos`, or `--windows`): `dx serve --hot-patch --linux -p incular-hot-reload-example --features hot-reload`.

Click **Increment** a few times, change anything marked "try editing" in [`examples/hot_reload/main.rs`](examples/hot_reload/main.rs), and save. The window updates and the count stays.

To use it in your own app, add a feature that turns on Incular's `hot-reload` support. Apps made with `cargo incular new` or `cargo incular init` already have it:

```toml
[features]
hot-reload = ["incular/hot-reload"]
```

`cargo incular hot-run` turns that feature on while it serves the app (by hand: `dx serve --hot-patch --linux --features hot-reload`). When `dx` is missing it says how to install it. `cargo incular run` never hot reloads: it runs the app the way `cargo run` does.

Hot reload only patches debug builds started by `dx`; `cargo run` and release builds are unaffected. It works on desktop only; `cargo incular hot-run web` reloads the page instead. Root builders and everything they build pick up new code immediately. Changes to struct fields, closure captures, or `main` need a restart. The [hot reload guide](https://fabortlabs.github.io/incular/docs/api/platform/hot-reload/) has the details.

## Start your own app

The quickest start is [`cargo incular`](#cargo-incular), which creates an app with desktop, mobile and hot reload features and an `Incular.toml`:

```sh
cargo install --git https://github.com/FabortLabs/incular incular-cli
cargo incular new hello-incular
cd hello-incular
cargo incular run
```

In a directory that already has code, `cargo incular init` makes the app there instead. When the directory already has a `Cargo.toml`, it adds only `Incular.toml` and lists the lines your `Cargo.toml` still needs.

Or set one up by hand:

```sh
cargo new hello-incular
cd hello-incular
cargo add incular
```

Replace `src/main.rs`:

```rust
use incular::controls_prelude::PrimaryButton;
use incular::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // State lives outside the build closure and survives every rebuild.
    let count = Signal::new(0_u32);

    let app = Application::new(move |_cx| {
        let increment = count.clone();
        let rows: Vec<Widget> = vec![
            // Reading the signal subscribes this build to it.
            Text::new(format!("Clicked {} times", count.get())).into(),
            PrimaryButton::builder()
                .label("Click me")
                .on_click(move || increment.update(|n| *n += 1))
                .build()
                .into(),
        ];
        Directionality::new(
            TextDirection::Ltr,
            Container::builder()
                .alignment(Alignment::CENTER)
                .child(
                    Column::builder()
                        .main_axis_size(MainAxisSize::Min)
                        .spacing(12.0)
                        .children(rows)
                        .build(),
                )
                .build(),
        )
        .into()
    })?;

    incular::run(app)?;
    Ok(())
}
```

Then `cargo run`. Clicking the button updates the signal, and only the text that reads it rebuilds.

## Components and icons

[Incular UI](https://github.com/FabortLabs/incular-registry) works the way shadcn/ui does: a component is not a dependency, its Rust source is copied into your app and is yours to change. It has more than 600 components, from buttons, dialogs and data tables to charts, chat and animated text, many of them ported from open-source web libraries, and over 300,000 icons from 222 icon libraries such as Lucide, Heroicons and Material Symbols.

[See them all running in the browser](https://fabortlabs.github.io/incular-registry/components/), or search from the terminal. In an app with [`cargo incular`](#cargo-incular) installed:

```sh
cargo incular search chart               # find components
cargo incular add button dialog          # copy them into src/ui, with what they need
cargo incular add evilcharts/area_chart  # one from a ported library
cargo incular icons house                # find icons in every library
cargo incular add icons/lucide/house     # only this icon goes in your app
```

`cargo incular update` later brings in changes to the components you have not edited. Each ported library and icon set keeps its own license; the site names it.

## cargo incular

`cargo incular` (the [`incular-cli`](tools/incular-cli/README.md) crate) creates, builds and runs Incular apps on desktop, Android, iOS and the web. It drives Cargo, the Dioxus CLI, Gradle, the Android SDK and Xcode for you.

```sh
cargo install --git https://github.com/FabortLabs/incular incular-cli
```

| Command | Does |
| --- | --- |
| `cargo incular new my_app` | Creates an app with `Cargo.toml`, `Incular.toml`, a counter in `src/main.rs` and an `AGENTS.md` for coding agents |
| `cargo incular init` | Makes the current directory an app, keeping the files already there |
| `cargo incular run` | Runs on this computer, like `cargo run`; arguments after `--` go to the app |
| `cargo incular hot-run` | Runs on this computer with hot reload, served by `dx` |
| `cargo incular run android` | Builds for the connected phone or emulator's ABI, installs, launches and shows the app's log |
| `cargo incular run ios` | Builds, installs and launches on the booted simulator (macOS) |
| `cargo incular run web` | Serves the app on this computer, opens the browser and shows the page's log; `hot-run web` also reloads it on every save |
| `cargo incular build android` | Builds an APK with every ABI in `Incular.toml` |
| `cargo incular build ios` | Builds a simulator app; `--device` builds for an iPhone |
| `cargo incular build web --dist` | Writes a site for any static web server |
| `cargo incular package` | Makes an installer for this system: MSIX, DMG, AppImage or Flatpak; see [Installers](docs/content/docs/api/platform/packaging.mdx) |
| `cargo incular devices` | Lists connected Android devices, booted iOS simulators and the browser |
| `cargo incular release` | Makes the key and the signed feed with which installed apps [update themselves](docs/content/docs/api/platform/updates.mdx) |
| `cargo incular size` | Says what makes the built app big, by section, crate, function and file, and compares two builds; see [App size](docs/content/docs/api/platform/app-size.mdx) |
| `cargo incular info` | Shows what the tool reads for the app: package, binary, `Incular.toml`, features, generated projects |
| `cargo incular search` | Lists the components in [Incular UI](#components-and-icons); `view <name>` prints one |
| `cargo incular icons house` | Finds icons in Incular UI; without words, lists the icon libraries |
| `cargo incular add button dialog` | Copies components into `src/ui`, where the code is yours to change |
| `cargo incular update` | Updates the components you have not changed; `diff` shows how yours differ |
| `cargo incular clean` | Removes the app's generated Android, iOS and web builds; `--all` removes every app's |
| `cargo incular doctor` | Checks the tools each platform needs and says how to install the missing ones |

`run` and `build` take `--release` (or `-r`), `--dist` (uses the workspace’s size-focused `[profile.dist]`, which apps from `cargo incular new` and `init` have, instead of `--release`), `--features a,b`, `--bin` or `--example`, `--app <dir>` or `-p <package>` to pick the app, and `--locked`, `--offline` or `--frozen`, which go to every Cargo command. `run android` takes `--device <serial>` when several are connected, and `run android`, `run ios` or `run web` take `--screenshot shot.png` to save a screenshot and the log, then stop. Every example in this repository is such an app: `cargo incular run android -p incular-counter-example`.

### Incular.toml

`Incular.toml` sits next to `Cargo.toml` and describes the app to each system. Only `id` is required:

```toml
[app]
name = "Hello"                 # shown under the app icon
id = "com.example.hello"       # Android applicationId; iOS gets each `_` as `-`
version = "1.0.0"              # default: the package version
build = 1                      # Android versionCode and iOS CFBundleVersion

[android]
min-sdk = 26
abis = ["arm64-v8a", "x86_64"]

[ios]
deployment-target = "16.0"

[permissions]                  # with the reason shown to the user
camera = "Scan receipts."
notifications = {}

[links]
schemes = ["hello"]            # hello://anything opens the app
domains = ["example.com"]      # so do its https addresses, on Android and iOS

[background]
tasks = true                   # scheduled tasks run after the app has closed, on Android and iOS
```

`[permissions]`, `[links]` and `[background]` write the Android manifest, `Info.plist` and desktop entry for you; see [Permissions and Links](docs/content/docs/api/platform/declarations.mdx). `[build]` picks the binary (`bin`) and the features of mobile builds (`mobile-features`, default `["mobile"]`) and web builds (`web-features`). Unknown keys and invalid values are errors that name the key. The generated Gradle project and app bundle go to `target/incular/<binary>/`; change `Incular.toml` rather than editing them. The [`incular-cli` README](tools/incular-cli/README.md) lists every key.

### Android and iOS setup

Run `cargo incular doctor` to see what is missing. In short:

- **Android:** the Android SDK in `ANDROID_HOME`, an NDK, JDK 17 or newer, Gradle on `PATH`, and the Rust targets (`rustup target add aarch64-linux-android x86_64-linux-android`).
- **iOS:** a Mac with Xcode, a booted simulator, and `rustup target add aarch64-apple-ios-sim` (`aarch64-apple-ios` for devices).

## What you can build

- **Reactive interfaces:** `Signal`, `Store`, `Preferences`, `Query`, `Memo`, `Effect`, and `Action` for local, shared, saved and server state, derived values, side effects, and asynchronous operations.
- **Typed forms:** `#[derive(TypedForm)]` for typed values and errors, checks that wait on a server, unsaved changes, and focus on the first error.
- **Translations:** `translations!` turns one file of texts per language into typed methods. Missing texts, wrong arguments and missing plural cases do not compile.
- **Formats:** `cx.formats()` writes numbers, percentages, ranks, dates and times in the language, region and clock of the user, and builds again when these change.
- **Rich desktop UI:** flexible layout, text and text editing, images, scrolling lists, forms, and custom canvas painting.
- **Interactive experiences:** pointer gestures, keyboard input, focus management, transitions, and animation.
- **Accessible applications:** platform-neutral semantics projected into native accessibility systems.
- **Layered design systems:** neutral widgets with optional themed Controls and Material components.
- **Full application flows:** routing, overlays, restoration, windows, and native desktop services.
- **Runtime diagnostics:** opt-in instrumentation and a standalone [DevTools](tools/incular-devtools/README.md) application.

## Other platforms

Desktop is the main target. The other hosts run the same widgets and are experimental:

- **Browser:** [`cargo incular run web`](#cargo-incular) builds an app for WebAssembly and opens it; `build web` writes the site to host. See the [web guide](https://fabortlabs.github.io/incular/docs/api/platform/web/).
- **Android and iOS:** [`cargo incular run android` or `run ios`](#cargo-incular) builds an app from its `Incular.toml`, installs it on a device, emulator or simulator, and shows its log. Device signing and store packaging are not supported yet.

## Feature flags

| Feature | Purpose | Default |
| --- | --- | --- |
| `desktop` | Native runner with Direct3D 11 on Windows, Metal on macOS, or Vulkan on Linux | Yes |
| `desktop-host` | Native desktop runner; pair it with at least one backend below | Via `desktop` |
| `d3d11`, `dx12`, `metal`, `vulkan`, `gl` | Select desktop backends. On Windows, enabling DX12, Vulkan, OpenGL or DevTools selects WGPU. | Optional |
| `static-dxc` | Bundle DXC for the DX12 backend, so first frames compile shaders in about a second on machines without the Windows SDK. Adds ~22 MB; the build downloads a prebuilt DXC and needs the Visual Studio component "C++ ATL for latest build tools". | No |
| `bundled-dictionaries` | Embed ICU4X word and line dictionaries. Without it, Windows uses its system ICU (Windows 10 version 1903 or later), macOS and iOS use `CFStringTokenizer`, and Android uses `android.icu` (Android 7.0 or later). | No |
| `controls` | Themed Incular controls | Yes |
| `material` | Material presentation; enables `controls` | Yes |
| `testing` | Headless `TestApp` and picture tests in `incular::testing`, for `[dev-dependencies]` | No |
| `devtools` | Diagnostics transport and runtime instrumentation | No |
| `hot-reload` | Live code patching in debug builds under `dx serve --hot-patch` | No |
| `web` | Browser host on `wasm32-unknown-unknown` with WebGPU and WebGL2 | No |

The main `incular::prelude` contains the neutral framework API. Import themed controls from `incular::controls_prelude` and Material components from `incular::material_prelude`.

## Documentation

- [What is Incular?](https://fabortlabs.github.io/incular/docs/introduction/what-is-incular/): the framework's mental model
- [Quick start](https://fabortlabs.github.io/incular/docs/introduction/quick-start/): build an app and add reactive state
- [API overview](https://fabortlabs.github.io/incular/docs/api/overview/): modules, preludes, and feature flags
- [Example gallery](examples/README.md)
- [Architecture](system-design/ARCHITECTURE.md): crate responsibilities and design boundaries

## Contributing

Incular is actively developed and pre-1.0. Contributions and feedback are welcome; see the [contribution guide](CONTRIBUTING.md), [code of conduct](CODE_OF_CONDUCT.md), and [security policy](SECURITY.md).

Licensed under [Apache-2.0](LICENSE).
