# cargo-incular

`cargo incular` creates, builds and runs Incular apps on desktop, Android and
iOS. On desktop it starts debug builds with hot reload; on Android and iOS it
generates the Gradle project or app bundle around Incular's native shell,
installs the app on a device, emulator or simulator, and shows its log. It
drives Cargo, the Dioxus CLI, Gradle, the Android SDK tools and Xcode's
command-line tools; it doesn't replace them.

```sh
cargo install --git https://github.com/FabortLabs/incular cargo-incular
```

## Commands

```sh
cargo incular new my_app            # a new app with an Incular.toml
cd my_app
cargo incular run                   # desktop, hot reloading when `dx` is installed
cargo incular run android           # build for the connected device's ABI, install, launch, show the log
cargo incular run ios               # build, install and launch on the booted simulator (macOS)
cargo incular build android         # an APK with every ABI in Incular.toml
cargo incular build ios             # a simulator bundle; --device for an iPhone
cargo incular doctor                # what each platform still needs
```

`run` and `build` take:

- `--release` for an optimized build.
- `--app <dir>` for an app outside the current directory, or `-p <package>`
  for a package in the current workspace. Without either, the tool uses the
  nearest directory above with an `Incular.toml`, else the package Cargo
  would pick in the current directory, else the workspace's only package.
- `--bin <name>` or `--example <name>` when the package has more than one
  binary (or set `bin` under `[build]`).
- `--features a,b` to replace the build's features.

`run` also takes:

- Desktop: `--no-watch` to start with `cargo run`, without hot reload.
- Android: `--device <serial>` to pick from several devices, and `--abi` to
  build another ABI than the device's.
- Android and iOS: `--no-logs` to launch and return, and
  `--screenshot <png> [--wait <seconds>]` to save a screenshot and the app's
  log, then stop the app.

From an Incular checkout, the bundled examples run the same way:

```sh
cargo run -p cargo-incular -- run android -p incular --example counter --abi x86_64
cargo run -p cargo-incular -- run ios -p incular --example counter --screenshot shots/counter.png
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

[ios]
deployment-target = "16.0"
info = {}                      # Info.plist entries, e.g. { NSCameraUsageDescription = "…" }
```

Unknown keys and invalid values are errors. Without an `Incular.toml` the app
gets the id `dev.incular.apps.<binary>`, which is fine for trying things out
but not for shipping.

The generated projects live under `target/incular/<binary>/{android,ios}`.
Gradle files whose contents didn't change are not rewritten, so Gradle's
caches stay warm. Edits there are overwritten; change `Incular.toml` instead.

## Desktop and hot reload

`cargo incular run` starts debug builds under
`dx serve --hot-patch` when the [Dioxus CLI](https://dioxuslabs.com/) is
installed (`cargo install dioxus-cli --locked`) and the app can hot reload:
it depends on Incular with the `hot-reload` feature, or has a feature that
turns it on (`hot-reload = ["incular/hot-reload"]`, which the tool enables).
Otherwise, and for release builds, it says why and uses `cargo run`. Hot
reload is desktop-only.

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
| Ownership | Developer tool that creates, builds, runs and screenshots Incular apps on desktop, Android and iOS from an `Incular.toml`. |
| API class | application; the library target exists for the tool's tests and is not a supported API. |
| Dependencies | `clap`, `anyhow`, `serde`, `serde_json` for `cargo metadata`, `toml` for `Incular.toml`; no framework crates. |
| Support | Desktop runs, Android APKs and iOS simulator runs; device signing and store packaging are not yet supported. |
