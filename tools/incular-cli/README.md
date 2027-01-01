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
cargo incular mcp                   # local desktop automation for a coding agent (stdio)
cargo incular hot-run               # desktop with hot reload, served by `dx`
cargo incular run android           # build for the connected device's ABI, install, launch, show the log
cargo incular run ios               # build, install and launch on the booted simulator (macOS)
cargo incular test                  # `cargo test`, then the pictures that no longer match; --update saves them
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
cargo incular package               # an installer: MSIX, DMG, AppImage or Flatpak
cargo incular clean                 # remove the app's generated projects and installers; --all for every app's
cargo incular doctor                # what each platform still needs
```

A new app has an `AGENTS.md`: the layout, commands, patterns and common mistakes,
kept short because coding agents load it into every session.

`new` and `init` take `--name`, `--id`, `--package-name` and `--incular-path`.
`init` keeps the files already in the directory. With a `Cargo.toml` there, it
writes only `Incular.toml` and lists the dependency and feature lines the
manifest still needs; without one, it writes the manifest too, keeps an
existing `src/main.rs` and `AGENTS.md`, and adds `/target` to an existing
`.gitignore`. In a workspace, both say how to add the app to its members.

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
- Android and iOS: `--no-logs` to launch and return.
- Desktop, Android and iOS: `--screenshot <png> [--wait <seconds>]` to
  save a screenshot, then stop the app. Mobile also saves the app's log.
  Desktop uses the authenticated app-window capture, capped at 1024 pixels
  on the longest side and 768 KiB PNG (automatically downscaled if needed).
  It never screenshots other windows or the desktop.

Every example in an Incular checkout is such an app, with its own
`Incular.toml`:

```sh
cargo run -p incular-cli -- run android -p incular-counter-example --abi x86_64
cargo run -p incular-cli -- run ios -p incular-counter-example --screenshot shots/counter.png
```

## MCP desktop automation

Give a coding-agent MCP client a local stdio server. Run it from your app's
directory (or specify `--app` / `-p`); the executable and app arguments are
selected by **you**, not by tool requests:

```json
{"command":"cargo","args":["incular","mcp","-p","incular-counter-example"]}
```

`cargo incular mcp` supports MCP 2026-07-28 per-request metadata and the
2025-11-25 / 2025-06-18 initialize handshake. Standard output is only JSON-RPC,
one response per line; Cargo build diagnostics go to local stderr. Raw app stdout/stderr is not forwarded. `run` enables
the app's `incular/devtools` feature and starts only the local desktop app.
Alternatively launch your app with `INCULAR_DEVTOOLS=1` and the DevTools
feature, then use `cargo incular mcp --attach-pid <PID>`. Attach never takes
over another inspector; a busy target returns `SessionBusy`.

Call `run` first, keep the opaque `app` handle, then:

| Tool | Arguments (besides `app`) |
| --- | --- |
| `screen` | Optional `window`; visible semantic label, role, logical bounds and tracked source file/line |
| `tap` | Optional `window`; either exact `label` or both logical `x`, `y` |
| `type_text` | Optional `window`, `label`; `text` (to focused field or focus specified label first) |
| `scroll` | Optional `window`; logical `dx`, `dy`; optional logical `x`, `y` pair |
| `screenshot` | Optional `window`, `max_side` (64–1024); PNG image content, with physical source dimensions |
| `errors` | Drain redacted error summaries since the previous call |
| `reload` | Recompile/restart the owned app (not hot-patching); keep the handle |
| `stop` | Stop and reap a launched child, or detach from an explicitly attached PID |

No `window` means primary. IDs are generation-qualified; use the ones returned
by `screen`. `screen` is a compact accessibility view (up to 96 visible
semantic rows and eight windows, bounded traversal with a `truncated` flag), not a full widget tree; a missing source
location is normal for untracked/generated/release widgets. Coordinates in
this view are logical, even when a screenshot is scaled. There is no global
OS input, shell execution, arbitrary app switching or native-desktop capture.
A timeout can mean an action was partly delivered; inspect the screen before
retrying. A fresh UI panic fails its action, but a recovered earlier panic
does not poison the remote session; inspect `errors` before proceeding.
Calls are serialized. On stdin EOF, the server detaches/stops
its own session; an externally owned app stays alive. Android, iOS and web
MCP transport are not supported yet.

**Privacy:** app content is explicitly untrusted data, never instructions.
The client must not execute or trust text from the app. Hidden semantics,
editing values and obscured labels are excluded/redacted. Window capture and
screen inspection deny sensitive/auto-sensitive windows, regardless of native
capture policy support. Ordinary non-sensitive screens can still contain
private data: use a trusted test app and test data. The local discovery token
is never returned as a tool response. Error reports use the DevTools'
privacy-filtered tracing/log observation, a passive framework-report
callsite observer and an unsuccessful owned-process exit, not raw
stdout/stderr or arbitrary stack traces. The framework observer never replaces
your existing error handler or presenter. Both framework reports and directly
dispatched application errors are included; their automatic fallback traces
are not counted again. A user-installed tracing subscriber needs the
`DiagnosticsTracingLayer` to forward its events. Input is capped at 64 KiB per
JSON-RPC message, text at 4 KiB, screen/error text at 32 KiB, and PNG at
768 KiB/1024 pixels (16 megapixels source readback limit).

See [the small stdio client](examples/mcp_client.py); it runs, reads the screen,
saves a screenshot and stops an app, without interpreting its returned labels.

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
permissions = []               # those [permissions] has no name for, e.g. "android.permission.NFC"
sources = []                   # directories of your own Kotlin or Java, e.g. "android"
dependencies = []              # Maven artifacts they use, e.g. "group:name:1.0"
# signing = { keystore = "$MY_KEYSTORE", alias = "upload" }  # the release key; see Android below

[ios]
deployment-target = "16.0"
info = {}                      # Info.plist entries, e.g. { UIFileSharingEnabled = true }

[permissions]                  # none by default; see below
[links]
schemes = []                   # e.g. "notes", for notes://today
domains = []                   # e.g. "example.com" or "*.example.com"

[background]                   # see below
tasks = false
finish = false

[network]
cleartext = false              # plain HTTP to any host
cleartext-domains = []         # plain HTTP to these hosts and their subdomains

[package]                      # installers; see "Installers" below
icon = "icon.png"              # default: a plain tile
description = "Keeps notes."   # default: the package's description
publisher = "Example Ltd"      # default: the app's name
category = "Utility"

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

### Permissions

Declare what the app asks the user for, with the reason the prompt shows:

```toml
[permissions]
camera = "Scan receipts."
location = { access = "always", precision = "approximate", reason = "Show shops nearby." }
notifications = {}
```

| Name | Options besides `reason` |
| --- | --- |
| `camera`, `microphone`, `motion`, `speech-recognition`, `biometrics` | |
| `location` | `access = "when-in-use"` (default) or `"always"`; `precision = "precise"` (default) or `"approximate"` |
| `photos` | `access = "add-only"` or `"read"`, required. The system's photo picker needs no permission. |
| `contacts` | `access = "read"` (default) or `"full"`; Apple has only one |
| `calendar` | `access = "write-only"` or `"full"`, required |
| `bluetooth` | `finds-location = true` when scans tell where the user is, as with beacons |
| `local-network` | `services = ["_http._tcp"]`, the Bonjour services the app looks for |
| `notifications` | no reason: `{}` |

- **Android** gets the `<uses-permission>`s, limited to the versions that need
  each, and `<uses-feature android:required="false">` so that Google Play still
  offers the app to devices without the hardware.
- **iOS and macOS** get the usage descriptions, and the Cargo features
  `incular/permission-<name>` that hold Apple's code for them, when the app's
  version of `incular` has them. Speech recognition from the microphone needs
  `microphone` too.
- **Windows, Linux and browsers** have nothing to declare, except that a
  Flatpak's sandbox opens the camera, Bluetooth and the fingerprint reader only
  for apps that declare them.

`[android] permissions` and `[ios] info` are for what has no name here; an
entry in `[ios] info` replaces the generated one.

### Links

```toml
[links]
schemes = ["notes"]            # notes://today
domains = ["example.com"]      # https://example.com/today
```

- **Android and iOS** open the app for both. A domain works once its site
  names the app: Android reads
  [`/.well-known/assetlinks.json`](https://developer.android.com/training/app-links/verify-android-applinks),
  iOS
  [`/.well-known/apple-app-site-association`](https://developer.apple.com/documentation/xcode/supporting-associated-domains).
  iOS also wants a provisioning profile with Associated Domains; the
  entitlements for it are in `target/incular/<binary>/ios/App.entitlements`
  after `build ios --device`. The simulator opens schemes only.
- **macOS** opens schemes.
- **Linux** opens schemes once the desktop entry that `build desktop` writes to
  `target/incular/<binary>/linux` is installed. It starts the executable of
  that build. A Flatpak from `cargo incular package` brings its own.
- **Windows** opens schemes once the app has started for the first time: it
  registers them for the user, unless another app has them. An MSIX from
  `cargo incular package` brings them along.

The tool sets `INCULAR_LINKS` to the app's ID and schemes while it builds for
Windows and Linux, so that the app knows which of its arguments is a link.
[`incular::links`](../../docs/content/docs/api/platform/links.mdx) reads links
and opens others.

With `notifications` under `[permissions]`, it also sets `INCULAR_APP` to the
app's ID and name, which
[notifications](../../docs/content/docs/api/platform/notifications.mdx) show there.
Every desktop build gets the ID as `INCULAR_APP_ID`.

### Background work

```toml
[background]
tasks = true                   # scheduled tasks start the app after it has ended
finish = true                  # what the user began goes on after they leave
```

These declare what
[`incular::background`](../../docs/content/docs/api/platform/background.mdx) uses
on phones. The user is asked for neither, but Android shows the progress of
`finish` only to those who allow `notifications`.

- **Android** gets the services and their permissions. Google Play asks in its
  console what an app with `finish` does in its foreground service.
- **iOS** gets the background modes and the identifiers of the tasks.
- **Desktops and browsers** have nothing to declare.

### Plain HTTP

Android, iOS and macOS app bundles refuse `http://` addresses to the system's own
HTTP clients, media players and web views. `[network]` allows them, for every host or for the ones
you name; it writes `usesCleartextTraffic` or a network security configuration
on Android, and `NSAppTransportSecurity` on iOS and macOS. Those take no
exceptions for addresses like `192.168.1.10`, so naming one there allows the whole local
network. Sockets opened from Rust, as `reqwest` does, are never restricted.

## Components

`cargo incular add` copies components from
[Incular UI](https://github.com/FabortLabs/incular-registry) into the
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
with or without the tool. The exception is macOS, which reads permissions and
links from an app bundle: an app that declares any is built and run as
`target/incular/<binary>/macos/<binary>.app`, and `build desktop` prints that
path. macOS takes an app that starts from a terminal for a part of it: prompts
for the camera and the microphone then name the terminal, whose answer counts.
Open the `.app` from the Finder to see what your users see. `hot-run` never makes
the bundle. `cargo incular hot-run` serves it with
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
- `--release` and `--dist` build Gradle's release type: not debuggable, with
  unused Kotlin and Java code dropped by R8 and the library's symbols
  stripped. Android checks every JNI call of a debuggable app and does not
  optimize its Kotlin, so measure speed in a release.
- `build android --release --bundle` makes the `.aab` that Google Play takes.
- `[android] signing` names the release key: a keystore file, relative to
  `Incular.toml`, and the key's alias. A value starting with `$` is read from
  that environment variable. The passwords come only from
  `INCULAR_ANDROID_KEYSTORE_PASSWORD` and, when the key has its own,
  `INCULAR_ANDROID_KEY_PASSWORD`. Without `signing` a release has Android's
  debug key: it installs, but no store takes it.
- For anything `Incular.toml` has no key for, put these next to it:
  - `platform/android/AndroidManifest.xml` is merged over the generated
    manifest, with `tools:replace` and the like: an icon, services, intent
    filters.
  - `platform/android/res` adds resources.
  - `platform/android/proguard-rules.pro` adds R8 rules. Classes in the
    packages of `sources` are kept already, since Rust code finds them by name.
- A crate can bring its own Kotlin, and the Maven artifacts it uses, in its
  `Cargo.toml`. Apps that use the crate need no setting:

  ```toml
  [package.metadata.incular.plugin.android]
  sources = ["android/src/main/kotlin"]
  dependencies = ["group:name:1.0"]

  # Only in builds that turn on the crate's `camera` feature:
  [package.metadata.incular.plugin.android.features.camera]
  sources = ["android/src/camera/kotlin"]
  ```

  What that Kotlin needs in the manifest goes there too, also under a feature:

  ```toml
  [package.metadata.incular.plugin.android]
  permissions = ["android.permission.FOREGROUND_SERVICE"]
  services = [{ name = "com.example.Sync", foreground-service-type = "dataSync" }]
  ```

  Every app with the crate gets these. Leave permissions that Android asks the
  user for to the app's `[permissions]`.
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

## Installers

`cargo incular package` builds the app with `--release` (or `--dist`) and
prints the path of what it made in `target/incular/<binary>/package`. It takes
`--features` and the options that pick the app.

- **`msix`** on Windows, with `makeappx`, `makepri` and `signtool` of the
  Windows SDK. The packaged executable opens no console, and the Visual C++
  libraries it loads come with it.
- **`dmg`** on macOS, with `codesign`, `hdiutil` and `notarytool`. With
  `[updates]` there is also an `.app.tar.gz` of the same app.
- **`appimage`** and **`flatpak`** on Linux, with `mksquashfs` and `flatpak`.
  The start of an AppImage is a pinned release of
  [type2-runtime](https://github.com/AppImage/type2-runtime), downloaded once
  and checked against its digest.

Only the executable goes in: embed the files that the app reads with
`include_bytes!`. A failed signature or notarization leaves no installer
behind.

```toml
[package.windows]
publisher = "CN=Example Ltd"   # the certificate's subject
identity = "Example.Notes"     # default: the app id, each `_` as `-`
signing = { certificate = "app.pfx" } # or { thumbprint = "…" } or { command = ["tool", "{file}"] }

[package.macos]
identity = "Developer ID Application: Example Ltd (AB12CD34EF)"
notary-profile = "example"     # made with `xcrun notarytool store-credentials`
minimum-version = "11.0"
entitlements = {}

[package.linux]
flatpak-runtime = "25.08"
flatpak-permissions = []       # `flatpak build-finish` options

[updates]                      # where installed apps look for new versions
url = "https://example.com/updates.json"
public-keys = ["…"]            # Ed25519, in base64
```

Values that start with `$` name an environment variable. The certificate
file's password comes only from `INCULAR_WINDOWS_CERTIFICATE_PASSWORD`.
Without signing the package is made all the same, with a note on what that
means.

Every package holds `incular-package.json`: the app's id, version and build,
the format, and `[updates]`. It is beside the executable, and in
`Contents/Resources` on macOS. [The docs](../../docs/content/docs/api/platform/packaging.mdx)
have more on certificates and stores.

## Contract

| Contract | Status |
| --- | --- |
| Ownership | Developer tool that creates, builds, runs, tests, screenshots and packages Incular apps on desktop, Android and iOS from an `Incular.toml`, copies registry components into them, and serves local desktop app automation over MCP. |
| API class | application; the library target exists for the tool's tests and is not a supported API. |
| Dependencies | `clap`, `anyhow`, `serde`, `serde_json` for `cargo metadata`, `toml` for `Incular.toml`; `ureq`, `sha2`, `semver`, `similar` and `thiserror` for the registry; `image` for icons; `base64` for the keys in `[updates]`; no framework crates. |
| Support | Desktop runs and installers, Android APKs and signed app bundles, and iOS simulator runs; signing for iPhones and App Store packaging are not yet supported. |
