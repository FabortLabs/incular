# Incular

[![Build](https://github.com/FabortLabs/incular/actions/workflows/build.yml/badge.svg)](https://github.com/FabortLabs/incular/actions/workflows/build.yml)

**Build native desktop apps in Rust with a declarative, retained UI framework.**

Incular combines composable widgets, reactive state, and a retained rendering pipeline. Describe your interface in Rust, connect it to application state, and let Incular update and render the parts that change. Its shared Winit desktop host and WGPU renderer run on Windows, Linux, and macOS.

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Feature-controlled public facade and application preludes. |
| API class | application; re-exports retain the defining API class under the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Re-exports inherit original API classes; platform features are target-specific. |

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
- **Runtime diagnostics:** opt-in instrumentation and a standalone DevTools application.

## A first window

```rust,no_run
use incular::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = Application::new(|_cx| {
        Container::builder()
            .padding(EdgeInsets::all(24.0))
            .alignment(Alignment::CENTER)
            .child(Text::new("Hello, Incular!").text_direction(TextDirection::Ltr))
            .build()
            .into()
    })?;

    incular::run(app)?;
    Ok(())
}
```

## Try Incular

You’ll need Rust **1.99 or newer**, a desktop environment, and a compatible GPU driver. Platform-specific setup is covered in the [installation guide](https://github.com/FabortLabs/incular/blob/master/docs/content/docs/introduction/installation.mdx).

```text
git clone https://github.com/FabortLabs/incular.git
cd incular
cargo run -p incular --example hello
```

The checkout includes a [gallery of examples](https://github.com/FabortLabs/incular/blob/master/examples/README.md), from controls and animation to navigation and custom rendering.

## Documentation

- [What is Incular?](https://github.com/FabortLabs/incular/blob/master/docs/content/docs/introduction/what-is-incular.mdx) — the framework’s mental model
- [Quick start](https://github.com/FabortLabs/incular/blob/master/docs/content/docs/introduction/quick-start.mdx) — build an app and add reactive state
- [API overview](https://github.com/FabortLabs/incular/blob/master/docs/content/docs/api/overview.mdx) — modules, preludes, and feature flags
- [Example gallery](https://github.com/FabortLabs/incular/blob/master/examples/README.md)
- [Architecture](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md) — crate responsibilities and design boundaries

## Feature flags

| Feature | Purpose | Default |
| --- | --- | --- |
| `desktop` | Native runner with Direct3D 11 on Windows, Metal on macOS, or Vulkan on Linux | Yes |
| `desktop-host` | Native desktop runner; pair it with at least one backend below | Via `desktop` |
| `d3d11`, `dx12`, `metal`, `vulkan`, `gl` | Select desktop backends. On Windows, enabling DX12, Vulkan, OpenGL or DevTools selects WGPU. | Optional |
| `static-dxc` | Bundle DXC for the DX12 backend, so first frames compile shaders in about a second on machines without the Windows SDK. Adds ~22 MB; the build downloads a prebuilt DXC and needs the Visual Studio component "C++ ATL for latest build tools". | No |
| `web` | Experimental browser runner for `wasm32-unknown-unknown` with both browser backends; build with default features disabled ([setup](https://github.com/FabortLabs/incular/blob/master/crates/incular-web/README.md)) | No |
| `web-host`, `webgpu`, `webgl` | Browser runner and its WebGPU / WebGL2 backends; each backend enables `web-host` | Via `web` |
| `web-minimal` | `web` without the JPEG, WebP and GIF decoders and the bundled Inter font, for smaller downloads. The app registers its own fonts | No |
| `web-default-font` | Inter Regular and Bold, 777 kB, because browsers expose no system fonts | Via `web`, `webgpu` and `webgl` |
| `bundled-dictionaries` | Embed ICU4X word and line dictionaries. Without it, Windows uses its system ICU (Windows 10 version 1903 or later), macOS and iOS use `CFStringTokenizer`, and Android uses `android.icu` (Android 7.0 or later). | No |
| `media` | The system's player behind `VideoPlayerController` and `AudioPlayer`: Media3 on Android (0.9 MB of the APK), AVPlayer on iOS and macOS, `MediaPlayer` on Windows, GStreamer on Linux (loaded when used) and `<video>` on the web | No |
| `biometrics` | `incular::biometrics`: checks the user by fingerprint or face, on the web through passkeys. | No |
| `store-review` | Google Play's review prompt behind `incular::store_review` on Android, with Play's library. Other systems need no feature | No |
| `bluetooth` | `incular::bluetooth`: finds and talks to Bluetooth Low Energy devices, on the web in browsers based on Chromium. | No |
| `markdown` | `incular::markdown`: an unstyled, selectable Markdown widget that stays cheap while text streams in. | No |
| `location` | `incular::location`: where the device is, once or as it moves, and how exact that is. Turns on `permission-location`. | No |
| `sensors` | `incular::sensors`: foreground motion, heading, pressure and step streams where hardware supports them. | No |
| `video` | `incular::video`: shows video frames of your own, and lets you read those of a camera. | No |
| `audio` | `incular::audio`: records from the microphones, and plays sound that the app makes as it plays. Enables `permission-microphone`. | No |
| `camera` | `incular::camera`: the device's cameras, with preview, photos and frames. Enables `video` and `permission-camera`. | No |
| `codec` | `incular::codec`: the system's video and audio encoders and decoders. Enables `video`. On Linux they are GStreamer's, loaded when used. | No |
| `screen-capture` | `incular::screen_capture`: captures the screen, as a stream of frames or a screenshot. Enables `video`. | No |
| `permission-bluetooth`, `permission-camera`, `permission-microphone`, `permission-location`, `permission-notifications` | What `incular::permissions` may ask for on iOS and macOS, where the code needs a text in `Info.plist`. Other systems need no feature. | No |
| `updater` | `incular::updates`: an installed desktop app updates itself from a signed feed, and goes back when a version fails. | No |
| `pdf` | `incular::pdf`: writes widgets to PDF files, with text that stays text. | No |
| `printing` | `incular::printing`: prints a PDF through the system's print window. | No |
| `secrets` | `incular::secrets`: keeps tokens and passwords in the system's own store, on the web encrypted in IndexedDB. | No |
| `controls` | Themed Incular controls | Yes |
| `material` | Material presentation; enables `controls` | Yes |
| `testing` | Headless `TestApp` and picture tests in `incular::testing`, for `[dev-dependencies]` | No |
| `devtools` | Diagnostics transport and runtime instrumentation | No |
| `hot-reload` | Live code patching in debug builds under `dx serve --hot-patch` | No |

The main `incular::prelude` contains the neutral framework API. Import themed controls from `incular::controls_prelude` and Material components from `incular::material_prelude`.

## Contributing

Incular is actively developed and pre-1.0. Contributions and feedback are welcome; see the [contribution guide](https://github.com/FabortLabs/incular/blob/master/CONTRIBUTING.md), [code of conduct](https://github.com/FabortLabs/incular/blob/master/CODE_OF_CONDUCT.md), and [security policy](https://github.com/FabortLabs/incular/blob/master/SECURITY.md).

Licensed under [Apache-2.0](https://github.com/FabortLabs/incular/blob/master/LICENSE).
