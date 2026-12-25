# incular-cli

`cargo incular` creates, builds and runs Incular apps on desktop, Android and
iOS. On desktop it runs the app like `cargo run`, or with hot reload under
`cargo incular hot-run`; on Android and iOS it
generates the Gradle project or app bundle around Incular's native shell,
installs the app on a device, emulator or simulator, and shows its log. It
drives Cargo, the Dioxus CLI, Gradle, the Android SDK tools and Xcode's
command-line tools; it doesn't replace them.

```sh
cargo install --git https://github.com/FabortLabs/incular incular-cli
```

## Commands

```sh
cargo incular new my_app            # a new app with an Incular.toml
cd my_app
cargo incular init                  # or: make the current directory an app, keeping its files
cargo incular run                   # desktop, like cargo run; `-- args` go to the app
cargo incular hot-run               # desktop with hot reload, served by `dx`
cargo incular run android           # build for the connected device's ABI, install, launch, show the log
cargo incular run ios               # build, install and launch on the booted simulator (macOS)
cargo incular build android         # an APK with every ABI in Incular.toml
cargo incular build ios             # a simulator bundle; --device for an iPhone
cargo incular devices               # connected Android devices and booted iOS simulators
cargo incular info                  # the package, binary, Incular.toml and features the tool uses
cargo incular search                # the components in the registry; words filter them
cargo incular icons house           # find icons; without words, their libraries by maker
cargo incular view button           # a component's example and source
cargo incular add button dialog     # copy components into src/ui
cargo incular diff                  # how your components differ from the registry's
cargo incular update                # update the components you haven't changed
cargo incular clean                 # remove the app's generated projects; --all for every app's
cargo incular doctor                # what each platform still needs
```

`new` and `init` take `--name`, `--id`, `--package-name` and `--incular-path`.
`init` keeps the files already in the directory. With a `Cargo.toml` there, it
writes only `Incular.toml` and lists the dependency and feature lines the
manifest still needs; without one, it writes the manifest too, keeps an
existing `src/main.rs`, and adds `/target` to an existing `.gitignore`. In a
workspace, both say how to add the app to its members.

`run`, `hot-run` and `build` take:

- `--release` (or `-r`) for an optimized build; not `hot-run`, which patches
  debug builds.
- `--app <dir>` for an app outside the current directory, or `-p <package>`
  for a package in the current workspace. Without either, the tool uses the
  nearest directory above with an `Incular.toml`, else the package Cargo
  would pick in the current directory, else the workspace's only package.
- `--bin <name>` or `--example <name>` when the package has more than one
  binary (or set `bin` under `[build]`).
- `--features a,b` to replace the build's features.
- `--locked`, `--offline` or `--frozen`, passed to every Cargo command.

`info`, `clean`, `add`, `diff` and `update` take the same `--app`, `-p`, `--bin` and `--example`.

`run` also takes:

- Desktop: arguments after `--`, passed to the app, as with `cargo run`.
  `hot-run` passes them on too.
- Android: `--device <serial>` to pick from several devices, and `--abi` to
  build another ABI than the device's.
- Android and iOS: `--no-logs` to launch and return, and
  `--screenshot <png> [--wait <seconds>]` to save a screenshot and the app's
  log, then stop the app.

Every example in an Incular checkout is such an app, with its own
`Incular.toml`:

```sh
cargo run -p incular-cli -- run android -p incular-counter-example --abi x86_64
cargo run -p incular-cli -- run ios -p incular-counter-example --screenshot shots/counter.png
```

## Incular.toml

Next to the app's `Cargo.toml`. Every key except `[app] id` is optional; the
values below are the defaults.

```toml
[app]
name = "my_app"                # shown under the icon; default: the binary's name
id = "com.example.my_app"      # Android applicationId; iOS gets each `_` as `-`
version = "0.1.0"              # default: the package version
build = 1                      # Android versionCode, iOS CFBundleVersion

[build]
bin = "my_app"                 # which binary, when the package has several
mobile-features = ["mobile"]   # features of Android and iOS builds, which drop default features

[android]
min-sdk = 26
abis = ["arm64-v8a", "x86_64"] # what `build android` packages; also armeabi-v7a
permissions = []               # beyond INTERNET, e.g. "android.permission.CAMERA"
sources = []                   # directories of your own Kotlin or Java, e.g. "android"
dependencies = []              # Maven artifacts they use, e.g. "group:name:1.0"

[ios]
deployment-target = "16.0"
info = {}                      # Info.plist entries, e.g. { NSCameraUsageDescription = "…" }

[registry]
url = "https://raw.githubusercontent.com/FabortLabs/incular-registry/dist" # or a directory
dir = "src/ui"                 # default: `ui` beside the file with `main`
```

Unknown keys and invalid values are errors. Without an `Incular.toml` the app
gets the id `dev.incular.apps.<binary>`, which is fine for trying things out
but not for shipping.

The generated projects live under `target/incular/<binary>/{android,ios}`.
Gradle files whose contents didn't change are not rewritten, so Gradle's
caches stay warm. Edits there are overwritten; change `Incular.toml` instead.

## Components

`cargo incular add` copies components from the
[Incular registry](https://github.com/FabortLabs/incular-registry) into the
app instead of adding a dependency, so you can change anything about them.
It also copies what they require, adds the crates they use with `cargo add`,
and declares the modules.

A component in a group is named with it: `cargo incular add magicui/marquee`
writes `src/ui/magicui/marquee.rs`.

Icons are added by library and name, and drawn by the component `vector`,
which comes with them:

```sh
cargo incular icons --from lucide                         # all of a library
cargo incular add icons/lucide/house icons/fa7-solid/user
```

This writes `src/ui/icons/lucide.rs` with `pub const HOUSE`, and
`src/ui/icons/fa7_solid.rs` with `pub const USER`. Icons you add later join
them, also when you have changed the file. `add` says what the library's
licence asks for.

- `registry.lock`, beside the components, records what was installed. Keep it
  in version control.
- `update` replaces files that are still as they were installed and leaves
  the ones you changed. When the registry changed such a file too, it says
  so: compare them with `diff`, or take the registry's with `--overwrite`.
- `add` stops before it writes anything when a file of the same name did not
  come from the registry.
- `--registry <url or directory>` or `INCULAR_REGISTRY` uses another registry
  than `Incular.toml` says. A registry is a set of static files, so any web
  host or a directory in your repository can be one. URLs must be `https://`,
  except on this computer.
- Each file is checked against its digest, and nothing is written outside the
  component directory. A registry's components are code that your app
  compiles and runs, so use only registries you trust.

## Desktop and hot reload

`cargo incular run` runs the app with `cargo run`, so it behaves the same
with or without the tool. `cargo incular hot-run` serves it with
`dx serve --hot-patch` instead. That needs the
[Dioxus CLI](https://dioxuslabs.com/) (`cargo install dioxus-cli --locked`)
and an app that can hot reload: it depends on Incular with the `hot-reload`
feature, or has a feature that turns it on (`hot-reload =
["incular/hot-reload"]`, which the tool enables). When either is missing,
`hot-run` stops and says what to add. Hot reload is desktop-only.

## Android

- Needs `ANDROID_HOME` (or `%LOCALAPPDATA%/Android/Sdk`), an NDK under it or
  in `ANDROID_NDK_HOME`, the Rust target for each ABI, JDK 17 or newer and
  `gradle` on `PATH` (or `INCULAR_GRADLE`). `cargo incular doctor` checks
  each.
- Dependencies that build C code with CMake (opus, aws-lc, …) use the SDK's
  newest `cmake` package and its Ninja; install one with `sdkmanager`
  (`cmake;4.1.2`, say). The tool exports the NDK as `ANDROID_NDK_HOME` and
  `min-sdk` as `ANDROID_PLATFORM`; variables you set win.
- When the app depends on `rustls-platform-verifier` (reqwest's default TLS
  does), the generated Gradle project fetches its Kotlin component from the
  crate's Maven repository, pinned to the lockfile version. Enable
  `incular/platform-verifier` so the shell initializes it.
- The app's binary is linked as a shared object. `incular-android`'s
  `JNI_OnLoad` registers the shell's native methods, and the activity calls
  the binary's C `main` once it starts, so apps keep an ordinary `fn main`.

## iOS

- Needs macOS with Xcode, a booted simulator for `run`, and the
  `aarch64-apple-ios-sim` (or `aarch64-apple-ios` for `build ios --device`)
  Rust target.
- The tool builds the binary, wraps it in a bundle with a generated
  `Info.plist` (UIScene manifest pointing at `IncularSceneDelegate`, then
  `[ios] info`), and signs it ad hoc.

## Contract

| Contract | Status |
| --- | --- |
| Ownership | Developer tool that creates, builds, runs and screenshots Incular apps on desktop, Android and iOS from an `Incular.toml`, and copies registry components into them. |
| API class | application; the library target exists for the tool's tests and is not a supported API. |
| Dependencies | `clap`, `anyhow`, `serde`, `serde_json` for `cargo metadata`, `toml` for `Incular.toml`; `ureq`, `sha2`, `semver`, `similar` and `thiserror` for the registry; no framework crates. |
| Support | Desktop runs, Android APKs and iOS simulator runs; device signing and store packaging are not yet supported. |
