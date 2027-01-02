# incular-cli

`cargo incular` creates, builds and runs Incular apps on desktop, Android, iOS
and the web. On desktop it runs the app like `cargo run`, or with hot reload
under `cargo incular hot-run`; on Android and iOS it generates the Gradle
project or app bundle around Incular's native shell, installs the app on a
device, emulator or simulator, and shows its log; for the web it writes a site
that any static web server can host, and serves it to your browser. It drives Cargo, the Dioxus CLI, Gradle, the Android SDK tools and Xcode's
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
cargo incular run web               # serve the app here, open the browser, show the page's log
cargo incular hot-run web           # the same, and build and reload the page on every save
cargo incular build web --dist      # a site for any static web server
cargo incular test                  # `cargo test`, then the pictures that no longer match; --update saves them
cargo incular build android         # an APK with every ABI in Incular.toml
cargo incular build ios             # a simulator bundle; --device for an iPhone
cargo incular assets                # the files and fonts that ship with the app; --out <dir> copies them for a page of your own
cargo incular devices               # connected Android devices, booted iOS simulators and the browser
cargo incular info                  # the package, binary, Incular.toml and features the tool uses
cargo incular api                   # the signatures most screens need, for coding agents
cargo incular search                # the components in the registry; words filter them
cargo incular icons house           # find icons; without words, their libraries by maker
cargo incular view button           # a component's example and source
cargo incular add button dialog     # copy components into src/ui
cargo incular diff                  # how your components differ from the registry's
cargo incular update                # update the components you haven't changed
cargo incular package               # an installer: MSIX, DMG, AppImage or Flatpak
cargo incular release keygen        # the key that signs the app's updates, once
cargo incular release sign FILE…    # the signed feed that offers packages to installed copies
cargo incular size --dist           # what makes the built app big; also `size android`, `ios` and `web`
cargo incular clean                 # remove the app's generated projects and installers; --all for every app's
cargo incular symbolize crash.txt   # resolve an exact archived build locally
cargo incular doctor                # what each platform still needs
```

A new app has an `AGENTS.md`: the layout, commands, patterns and common mistakes,
kept short because coding agents load it into every session. It also has a
`clippy.toml` and enables `clippy::disallowed_methods`: run `cargo clippy`
for hints about blocking UI calls and clocks or threads unavailable on the web.
These are warnings, not a thread detector; narrowly allow a call in intentional
native-only worker code.

`new` and `init` take `--name`, `--id`, `--package-name` and `--incular-path`.
`init` keeps the files already in the directory. With a `Cargo.toml` there, it
writes only `Incular.toml` and lists the dependency and feature lines the
manifest still needs; without one, it writes the manifest too, keeps an
existing `src/main.rs`, `AGENTS.md`, and either spelling of the Clippy
configuration, and adds `/target` to an existing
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
- Web: `--port <port>` instead of 8080 or the next free one, and `--no-open` to
  only print the address. `hot-run web` takes them too.
- Android: `--device <serial>` to pick from several devices, and `--abi` to
  build another ABI than the device's.
- Android and iOS: `--no-logs` to launch and return.
- `--screenshot <png> [--wait <seconds>]` to save a screenshot, then stop the
  app. Android, iOS and the web save the app's log too. It fails when the app
  did, so it is also a quick test for CI. Desktop uses authenticated app-window
  capture, capped at 1024 pixels on the longest side and 768 KiB PNG
  (automatically downscaled if needed). It never screenshots other windows or
  the desktop.

Every example in an Incular checkout is such an app, with its own
`Incular.toml`:

```sh
cargo run -p incular-cli -- run android -p incular-counter-example --abi x86_64
cargo run -p incular-cli -- run ios -p incular-counter-example --screenshot shots/counter.png
cargo run -p incular-cli -- run web -p incular-counter-example --release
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

## Readable release crashes

Distribution builds (`--dist`), desktop installers (`cargo incular package`)
and release Android App Bundles keep symbols for the **same linked image**,
not a second build guessed to have the same addresses. Plain `build --release`
and `run --release` retain the normal Cargo profile, with no extra debug
information or symbol archive. Capture uses `line-tables-only` for native
functions, inlined frames, files and lines, rather than full variable/type
debug information. The tool prints the build
ID and the local archive directory. Native symbols go under
`target/incular/.symbols/<app-id>/<target>-<hash>/<version>/<build-id>/`.
The Cargo artifact stays unstripped in its build cache; the native distributable
has the original executable name with debug information removed, in the generated
app output (distribution builds also strip ordinary symbols where supported).
Debug builds and ordinary `cargo run`/hot reload are unchanged.

- Linux and Android: GNU build ID and split ELF debug data using
  `llvm-objcopy` (Android uses the selected NDK). A release app bundle uses
  Gradle's `ndk.debugSymbolLevel = "FULL"` with the unstripped native library,
  and the tool checks that the finished AAB contains a stripped native
  library and matching line-information Play metadata for each ABI. APKs use the
  stripped copy. [Android native symbols](https://developer.android.com/build/include-native-symbols)
- macOS and iOS: Mach-O UUID and `dsymutil`'s matching dSYM, with stripped
  binaries signed as before.
- Windows (MSVC): matching CodeView PDB GUID and age read directly from the
  PDB, and a local PE/PDB pair; the installed executable keeps its CodeView
  identity. No external PDB inspection tool is needed. GNU Windows images
  without a PDB cannot be archived.
- Web: preserve function names in the actual post-bindgen published Wasm
  module; the local archive hashes that exact module, not raw Cargo Wasm
  with different function indices. `incular-build.json` in the generated
  site gives its version and full build ID. Keep this file with the relevant
  deployment's crash report.

The optional native archive tools are LLVM objcopy/strip
(`rustup component add llvm-tools-preview`) and Apple `dsymutil`
(Xcode command-line tools). If one is unavailable, the build warns once
and keeps its normal Cargo profile and stripping. An executable without a
usable build identity cannot be archived either; the normal stripped build
is retained. A mismatched identity or a broken AAB still fails the build.
For local decoding install `llvm-symbolizer`; its executable may be set with
`INCULAR_LLVM_SYMBOLIZER`, or objcopy with `INCULAR_LLVM_OBJCOPY`.
`symbolize` remains strict: missing tools, missing or mismatched symbols are
errors, never success with guessed names.
Set `INCULAR_SYMBOLS=0` on a build to retain the prior build/strip workflow
without archiving. Back up archives before `cargo clean` or
`cargo incular clean --all` (ordinary per-app clean does not remove archives).
The debug data can include private source paths; it stays local and is
never uploaded by the tool. AAB Play metadata is the intentional packaging
exception.

Run from the original app directory (or select it with `--app`):

```sh
cargo incular build --dist
cargo incular symbolize crash.txt
```

A small normalized crash report looks like the following. Use the actual
printed build ID and faulting image-relative PC(s), not the illustrated values:

```text
version 1.2.3
build-id elf-0123456789abcdef0123456789abcdef01234567
pc 0x142a
pc 0x1820
```

For an Apple image use `macho-<32 hex UUID digits>`; for Windows use
`pdb-<32 hex GUID digits>-<decimal age>`. PCs are offsets from the image's
load base (for a Windows debugger, the module RVA); subtract the base for
absolute ASLR process addresses. Android tombstone entries with `pc` and
`BuildId:` and Apple `.ips` JSON with `usedImages`/image offsets can also
be read directly. A browser stack needs the exact `wasm-<64 hex SHA256>`
ID from its deployment; put `build-id ...` above `wasm-function[42]`
stack entries, or `wasm-function 42` lines. Unknown images stay explicitly
unresolved. An ordinary backtrace with no identity, a binary minidump, or
a wrong version is not guessed at. If identical IDs exist under several
versions, provide the version. No network symbol server is contacted.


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
web-features = ["web"]         # features of web builds; default: mobile-features with web for mobile

[assets]                       # files that ship with the app; see below
include = ["assets"]           # default: everything in assets/, if there is one
exclude = []                   # e.g. "assets/**/*.psd"
preload = []                   # what a web app loads before it starts

[fonts]
# Inter = "assets/fonts/Inter.ttf"   # a family and its files, or a list of them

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

[web]
base = "/shop/"                # the site's folder with the app; only for routes in the path, no default

[network]
cleartext = false              # plain HTTP to any host
cleartext-domains = []         # plain HTTP to these hosts and their subdomains

[package]                      # app branding and installers
icon = "icon.png"              # optional app/launch branding; installers otherwise use a plain tile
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

`incular::app_build_version!()` in the app's code returns the same `version` and
`build` that the packages get, on desktop too. To set them from CI, set
`INCULAR_BUILD_NAME=1.2.0` and `INCULAR_BUILD_NUMBER=42` for `cargo incular`;
they replace both keys everywhere. A plain `cargo build` doesn't read
`Incular.toml`, so there the macro sees only these variables.

The generated projects live under `target/incular/<binary>/{android,ios,web,desktop}`.
Gradle files whose contents didn't change are not rewritten, so Gradle's
caches stay warm. Edits there are overwritten; change `Incular.toml` instead.

### Install matched DevTools and widget previews

From an app or library package with a resolved `incular` dependency and
`Cargo.lock` (or select it with `--app DIR` or `-p PACKAGE`):

```sh
cargo incular devtools --install
cargo incular devtools --target-pid 12345
cargo incular preview --install
cargo incular preview --web-server
```

`--install` explicitly installs or refreshes just that companion and exits.
It uses Cargo's locked install with one build job and the exact SDK version
resolved for this package (not the CLI version or another workspace package).
The install root is `<target>/incular-tools/<version>/<source>/`, never
the machine-wide Cargo bin directory. Launch checks the exact reported
version and never installs automatically or searches for an arbitrary tool
on PATH. Use `--offline` for cached dependencies only. If the matching
registry release has not been published, use a full matching local Incular
checkout; a resolved local/Git checkout uses its own companion source and
local preview SDK path. Re-run `--install` after local SDK source changes.

DevTools connects to a running app's opt-in diagnostics; the desktop chooser
is used without a PID. The previewer discovers public zero-argument
`incular::widget_preview!` factories in the selected library and serves
a local WebGPU gallery. Its normal launch is offline; `--online` explicitly
allows the preview's build to retrieve missing dependencies. It needs
`wasm32-unknown-unknown`, compatible `wasm-bindgen` and a WebGPU browser.
Use `--watch` or `--no-watch`, `--machine` and `--restart-on-stdin` for
editor integrations. Tools select the SDK package independently of flavor;
app build-only variables are not forwarded to the tools.

### Build flavors and build-only variables

Keep production settings in the base `Incular.toml`, then override only the
differences in a named flavor:

```toml
[app]
name = "Notes"
id = "com.example.notes"
version = "1.2"
build = 7

[flavors.staging.app]
name = "Notes Staging"
id = "com.example.notes.staging"
build = 11

[flavors.staging.web]
base = "/staging/"
```

```sh
cargo incular run android --flavor staging
cargo incular build web --flavor staging --build-number 42
cargo incular package --flavor staging --env-file local-build.env
cargo incular info --flavor staging
```

Tables merge recursively, arrays and scalar values replace the base value.
No flavor is implicit. Names are lowercase, begin with a letter, use letters,
digits, underscores or hyphens (1–48 characters; Windows device names are
reserved). Select a different app ID in each flavor when installed variants
should coexist. Paths are still relative to the same app's config.
`--build-number` overrides `INCULAR_BUILD_NUMBER`, then the flavor, then the
base. `INCULAR_BUILD_NAME` overrides the resolved version as before. Both
the real app package and `app_build_version!()` receive that resolved version.

Flavor builds use their own Cargo target and build directory:
`<target>/incular-flavors/<flavor>/`, with generated projects and installers
under its `incular/<binary>/`. The base build is untouched; separate dependency
caches can increase disk use. Use `cargo incular clean --flavor staging` to
remove that flavor's generated projects, not Rust's cached build artifacts.
Flavor desktop runs use the resolved packaged asset list (not the base
source asset loader). Web hot-run watches the selected env files; desktop
hot-run using the external dx tool cannot guarantee isolated assets or
build-only variables and reports an error for those options. Use normal
build/run instead. The ordinary `cargo incular test` remains a Cargo test
command, not a named app-flavor build.

Optional `--env KEY=VALUE` and repeatable `--env-file FILE` supply literal
variables to the app compiler/build scripts. Read files relative to where
you invoke the CLI, even with `--app`. Each UTF-8 file is at most 1 MiB;
the combined input is at most 1 MiB and 256 variables. Blank/comment lines
are ignored; split at the first equals sign, retain the value verbatim
(including spaces, quotes, `=` and `#`), no shell expansion or execution.
Keys are ASCII identifiers. Duplicate names within the supplied files
or within CLI entries are errors (case-insensitive on every OS); CLI
entries deliberately override a file's key. Compiler and CLI control
variables such as `CARGO_*`, `RUST*`, `INCULAR_*` and `PATH` are reserved.
The process environment itself retains the existing behavior.

The CLI does not write these values to app config, manifests or web assets,
and does not forward them into a normal app launch. It rejects explicitly
supplied env files (including exact copies and aliases) among the app's
assets/fonts and platform resource overlays. Keep env files outside those
directories and out of source control. Do not pass secrets at the command
line, where the OS may expose them to other processes. Build scripts and app
source are trusted code: they can deliberately print values or embed them
into compiled binaries or browser code. Never treat client-side data as a
secret; use build variables only for their intended build-time purpose.

### App icon and launch branding

Set one image in `Incular.toml`:

```toml
[package]
icon = "icon.png"
```

Use a square PNG from 512 to 8192 pixels, at most 64 MiB. Paths are
relative to the config. Keep it outside the bundled assets unless the app
also needs the original file. The same image supplies installer icons and:

- Android: density-specific launcher and adaptive icons with safe-area
  padding, and a white launch screen (Android 12+ uses the native splash
  API). The activity restores its ordinary theme before app UI starts.
  An app's explicitly supplied manifest/theme can override this.
- iOS: a generated AppIcon asset catalog (opaque white behind transparent
  pixels) and launch-screen image; Xcode compiles these for the selected
  device/simulator. Explicit `[ios.info]` icon/launch settings win.
- macOS: a branded app bundle, including normal `cargo incular build desktop`
  builds. Linux: a generated desktop entry and icon in the generated
  project; install the entry or use the packaged application's icon.
- Windows: MSIX installer/taskbar icons and an optional system splash
  bitmap. Windows decides whether the packaged launch shows it. This is
  not a resource editor for the standalone Win32 executable or a guarantee
  of a system launch screen on desktop. macOS and Linux do not have a
  corresponding common native app launch screen.
- Web: favicon and the default loading page's logo until the first frame.
  An existing favicon in `platform/web` takes precedence; custom
  `index.html` templates can use `{{loading}}` for the generated loader.

Without the setting, normal builds retain their previous launch behavior
and packaging retains its default tile. This does not change in-app window
icon selection or paint a splash over an app after its first frame.

### Files and fonts

Everything in `assets/` ships with the app. The key of a file is its path beside
`Incular.toml`, as in `AssetImage::new("assets/logo.png")`. Paths and patterns
in `[assets]` and `[fonts]` are relative to `Incular.toml` too: a directory
takes everything in it, `*` and `?` stand for characters of one name, and `**`
for any number of directories. The files of `[fonts]` ship without being
included, and the app registers them under the family before its first frame.

Every package has them in a directory named `incular_assets`. `cargo incular
build` prints the program in `target/incular/<binary>/desktop`, which holds both;
an app without files is still just the program Cargo built. Installers have the
directory beside the program too, and a macOS `.app` in `Contents/Resources`.
In a site its name ends with a digest of the files, and the page names it.
`cargo incular assets --out dist` makes `dist/incular_assets` for a page of your
own with `<meta name="incular-assets" content="incular_assets/">`.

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

### Shortcuts

```toml
[[shortcuts]]
title = "New note"
link = "notes://new"           # its scheme is one of [links] schemes
```

Actions behind the app's icon. Android gets them as static shortcuts, iOS in
`Info.plist`, and Linux as actions of the desktop entry. On Windows and macOS the
app shows them itself: the tool sets `INCULAR_SHORTCUTS` for the build.
[The docs](../../docs/content/docs/api/platform/app-icon.mdx) have more.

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
the bundle. `cargo incular hot-run` serves it with `dx serve --hot-patch`
instead, and `hot-run web` is described [below](#web). That needs the
[Dioxus CLI](https://dioxuslabs.com/) (`cargo install dioxus-cli --locked`)
and an app that can hot reload: it depends on Incular with the `hot-reload`
feature, or has a feature that turns it on (`hot-reload =
["incular/hot-reload"]`, which the tool enables). When either is missing,
`hot-run` stops and says what to add. Patching is desktop-only; `hot-run web`
needs neither.

## Android

- Needs `ANDROID_HOME` (or `%LOCALAPPDATA%/Android/Sdk`), an NDK under it or
  in `ANDROID_NDK_HOME`, the Rust target for each ABI, JDK 17 or newer and
  `gradle` on `PATH` (or `INCULAR_GRADLE`). `cargo incular doctor` checks
  each.
- Dependencies that build C code with CMake (opus, aws-lc, …) use the SDK's
  newest `cmake` package and its Ninja; install one with `sdkmanager`
  (`cmake;4.1.2`, say). The tool exports the NDK as `ANDROID_NDK_HOME` and
  `min-sdk` as `ANDROID_PLATFORM`; variables you set win.
- When the app depends on `rustls-platform-verifier` (the `network-images`
  feature and reqwest's default TLS do), the generated Gradle project fetches
  its Kotlin component from the crate's Maven repository, pinned to the
  lockfile version. Enable `incular/platform-verifier`, which `mobile` turns
  on, so the shell initializes it.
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

## Web

- Needs the Rust target: `rustup target add wasm32-unknown-unknown`. The first
  build installs the `wasm-bindgen` version of the app's `Cargo.lock` with
  `cargo install`, in Cargo's home directory, unless that version is on `PATH`.
- `build web` writes `target/incular/<binary>/web`: `index.html`, a script and
  the `.wasm` module. Copy it to any static web server. The names of the
  script, the module and the directory with the app's files change with every
  version, so browsers can keep them for good and need to ask only for
  `index.html` again. `run` and `hot-run` write to directories of their own, so
  this one holds only what `build web` made last.
- Ship `--dist`, the smallest build, and let the server compress the files.
  Debug builds are large and slow.
- `run web` serves the site at `http://localhost:8080`, to this computer only,
  and shows the page's console and errors in the terminal.
- `hot-run web` builds again and reloads the page when a source changes or is
  added, in the app or a local crate, and when a `Cargo.toml`, `Incular.toml` or
  a file in `platform/web` does. The app starts over, with what it restores from
  the browser's storage. When a build fails, the page stays as it is.
- `run web --screenshot shot.png` uses a headless Chrome, Chromium or Edge, from
  `PATH`, the usual places or `CHROME_EXECUTABLE`. It fails when the app drew
  nothing in `--wait` seconds, or left an error unhandled. As root, or with `CI`
  set, Chrome runs without its sandbox, which works in neither.
- Files in `platform/web`, next to `Incular.toml`, are copied into the site: a
  `favicon.svg`, `.png` or `.ico`, which the page then links to, or a
  `robots.txt`. An `index.html` there replaces the page. It needs `{{app}}` at
  the start of its `<head>`, where the tool puts what loads the app, and may use
  `{{name}}`. The `<html>` element's `data-incular` is `loading`, then `ready`
  when the app has drawn, or `failed` or `unsupported`: use it to style a
  loading screen.
- An app works in any folder of a site. One that keeps its routes in the path
  (`UrlStrategy::Path`) must know the folder: set `base` under `[web]`, and let
  the server answer the routes with `index.html`.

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

### Updates

An app with the `updater` feature of `incular` updates itself from a signed
feed; see [Updates](../../docs/content/docs/api/platform/updates.mdx).
`release keygen` makes the private key, in a new file that only you may read (on
Windows, whoever may read its directory), and prints `[updates]` with the public
one. It refuses a place from which Git would take the key along. `release sign` takes packages from any
system and writes `updates.json`:

```sh
INCULAR_UPDATE_KEY=incular-update.key cargo incular release sign \
  Notes-1.2.0-x86_64.AppImage Notes-1.2.0-aarch64.app.tar.gz \
  --feed updates.json --url-base https://example.com/downloads --notes "Faster search."
```

- `INCULAR_UPDATE_KEY` holds the key itself or the path of its file. Two with a
  comma between them sign for a change of keys.
- `--feed` is the feed as it is now. Its earlier releases stay, up to ten, and
  so do this version's files for other systems.
- `--withdraw 1.2.0` takes a release out of `--feed`, with or without new files.
  Copies refuse a feed from before the newest one they have seen.
- `-o` names the new feed [default: `updates.json`]. Upload the packages first.

The command uploads nothing. It refuses a key that is not in `public-keys`, and
files that are not of the version and build in `Incular.toml`, going by their names.

## App size

`cargo incular size` builds the app with `--release` (or `--dist`) and lists
its sections, crates, functions and embedded files, 20 rows each, largest
first. Below them stand the Cargo features of `incular` that bring in a large
part. `size android`, `size ios` and `size web` list the files of the package or
site too, raw and compressed; they build the program a second time, with names.

- `--json <file>` writes the whole report, with the 500 largest functions.
- `--compare <file>` shows what changed since such a report.
- `--file <path>` looks into a program, an `.apk`, `.aab` or `.ipa`, or the
  folder of a web app, and builds nothing. Without function names in it, it
  says nothing about crates.

Function names and debug info are never counted. A generic function counts for
the crate that wrote it, so much of `std` is code for the app's own types.
Only programs for Linux, Android and the web say how long a static is;
elsewhere, statics are part of what has no name. On Windows the names come
from the linker's map, so `--file` reads `app.map` beside `app.exe`.

## Contract

| Contract | Status |
| --- | --- |
| Ownership | Developer tool that creates, builds, runs, tests, screenshots and packages Incular apps on desktop, Android, iOS and the web from an `Incular.toml`, copies registry components into them, and serves local desktop app automation over MCP. |
| API class | application; the library target exists for the tool's tests and is not a supported API. |
| Dependencies | `clap`, `anyhow`, `serde`, `serde_json` for `cargo metadata`, `toml` for `Incular.toml`; `ureq`, `sha2`, `semver`, `similar` and `thiserror` for the registry; `image` for icons; `base64` for the keys in `[updates]`; of Incular `incular-assets`, which finds an app's files, and `incular-package`, the form of what packages and feeds hold. |
| Support | Desktop runs and installers, Android APKs and signed app bundles, iOS simulator runs, and web sites with a local server; signing for iPhones and App Store packaging are not yet supported. |
