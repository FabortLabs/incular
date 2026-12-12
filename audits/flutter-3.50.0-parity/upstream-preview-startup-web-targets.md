# Widget preview startup and web targets

Pinned `widget_preview_test.dart:466` passed with the Flutter SDK's
test feature flag disabled, using a writable isolated HOME and pub cache.
It emits the specific instruction to enable Flutter Web and does not
record preview launch timing. Incular has no equivalent SDK web flag,
but now checks its required WebAssembly binding generator before
starting Cargo metadata or generating a web preview scaffold. A real
machine-mode CLI test with a missing `--wasm-bindgen` executable
verifies that only read-only project location is allowed, no scaffold
is created, no started event is emitted, and the error identifies the
missing tool and recommends installing `wasm-bindgen-cli`. Unlike
Flutter's launch timing, Incular's initializing event can still be
emitted. This is a paired difference, not a match of feature flags
or event schemas. If the tool exists but reports an incompatible version,
the CLI compares it to the generated workspace lock before invoking the
compiler. Both the default offline lock reconciliation and `--locked`
reject the mismatch without a build, a started event, or a change to the
source project's lockfile. The version is queried once and reused when
checking the lock again during packaging before generating bindings.

The first browser-target run stopped during Dart package resolution.
The shallow checkout was at the right source commit, but Flutter
reported its SDK version as `0.0.0-unknown` without the release tag.
Fetching the upstream `3.50.0` tag (exactly
`ab2912035e160d9cad6306df307576da6128ebdb`) and running
`flutter --version --machine` restored the official SDK metadata
without changing the source or dependencies. A focused offline
resolver check then found both `flutter` and `flutter_test`.

The repeated run passed the original no-target case (:1060) after
creating the real SDK project. A second run with a longer deadline
passed both remaining originals. Chrome won even when the fixture
registered Edge first (:1086), and Edge was selected when Chrome
was absent (:1113). These are selection assertions against Flutter's
stubbed device manager, not claims that real Chrome and Edge processes
started.

The native command now prefers Chrome or Chromium, falls back to Edge,
and fails before generating the host if no supported browser is found.
Three focused native tests exercise both orders and unavailable
executables; a separate Linux CLI process with no browsers on PATH
exits without generating a scaffold. The preference and fallback
match the original :1086 and :1113 assertions. The no-browser case is
a paired difference because the native error recommends its own
`--web-server` command rather than Flutter's installation instructions.

## Online and offline dependency preparation

The unchanged dependency-install original (:1006) passed again. Flutter
starts with online Dart Pub, cleans its generated scaffold, and repeats
with `--pub --offline`. It checks that the actual invocations only
contain the offline flag in the second run.

Incular keeps the safe offline default and now accepts explicit
`--offline` or `--online`. The latter allows, but does not override, the
configured Cargo network policy. The two choices cannot be combined.
The setting follows the isolated preview Cargo update and the locked
one-job WASM build at startup and on either kind of rebuild. Source
workspace location and metadata remain frozen, and the project's lockfile
does not change. `--locked` skips generated-lock reconciliation in either
mode. The real CLI test runs the isolated Cargo update under a test-wide
offline Cargo setting and records the final compiler invocation before
starting it. It checks both modes, the default, conflicting flags, source
discovery arguments, and unchanged source lock bytes.

This is a paired difference: the dependency commands and defaults are
different, and the native test does not claim to fetch online packages or
start a browser. It verifies where the selected policy reaches Cargo.

The exact dependency-mode original can be repeated with
`flutter widget-preview invokes pub in online and offline modes` as the
test name. The isolated disabled-web command is:

```bash
HOME="$PWD/.tmp/dot-home" PUB_CACHE="$PWD/.tmp/pub-cache" \
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh tooling widget_preview_test.dart \
  'flutter widget-preview start exits if Flutter Web is disabled'
```

## Real browser startup

The unchanged integration smoke test
`widget_preview_smoke_test.dart:50` passed on pinned Flutter and
Linux headless Chrome. It created the actual scaffold and manifest,
resolved dependencies, compiled and loaded the preview application,
established the debug service, and emitted `Done loading previews.`
The runner then stopped Chrome and exited normally.

Unlike the browser-selection unit fixtures, this crossed the real
compiler and browser boundary. The Incular counterpart now does too:
it generates a scaffold from the explicitly selected Cargo project,
keeps the project's custom index, and compiles the generated registry
with the pinned vendored WGPU and `wasm-bindgen`. The production
`PreviewWebServer` serves the generated bundle over loopback. A test
then starts real headless Chromium. Readiness follows a submitted
WebGPU canvas frame. The screenshot contains all 944 expected pixels from the two
selected previews (34 × 20 and 22 × 12) and no pixels in the
unselected project's color.
The default cloud Chromium configuration lost its GPU queue with both
the old and new HTTP servers; Chromium with ANGLE Vulkan passed without
changing Incular's renderer.

This remains a paired difference. Incular now has an automatic
browser startup command, but the native command does not connect
the Dart debugging service or emulate Flutter's launch log. The
native browser uses WebGPU alone; there is no fallback renderer.

```bash
CHROME_EXECUTABLE=/path/to/chrome bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  tooling-integration widget_preview_smoke_test.dart 'flutter widget-preview start smoke test'
```

Native counterpart (requires the Rust `wasm32-unknown-unknown` target,
the lockfile version of `wasm-bindgen`, and Chromium):

```bash
CHROME_EXECUTABLE=/path/to/chrome WASM_BINDGEN=/path/to/wasm-bindgen \
  INCULAR_PREVIEW_WASM_TARGET="$PWD/target" \
  cargo test --locked --offline -j1 -p incular-devtools --features preview-discovery \
    --test flutter350_preview_compiled_host \
    generated_web_host_serves_the_selected_preview_and_presents_webgpu_pixels \
    -- --exact --ignored --nocapture --test-threads=1
```

## Repeat startup reuses the generated scaffold

The unchanged pinned :91 integration test started a real Chrome
preview twice. Both runs reached readiness and exited normally;
the scaffold was created only on the first launch.

Incular's mounted project preparation also generates the host
manifest and cache marker only once. The focused native test pinned
both real files to a recorded modification time before the second
preparation; their bytes and timestamps all stayed untouched.
Deleting the output or changing the template still triggers repair
or regeneration. All seven focused project tests passed.

This is a paired difference for reuse of generated artifacts:
Flutter runs the actual browser both times; Incular's native
reuse test is Cargo-based and does not launch the browser twice.

## HTTP-only web-server startup

The exact pinned :54 integration fixture passed with
`--web-server`. It selected Web Server, compiled the generated
preview app, and reported that the entrypoint was being served on
a loopback HTTP port before orderly exit. This checks actual serving,
not a mock device-selection line, and does not claim the browser
debug extension was connected.

Incular now builds the selected Cargo project and starts a real
server through `incular-preview start --web-server`. The registration
remains a paired difference: Flutter asserts its Dart scaffolding
and web-build progress messages; Incular reports an offline Cargo
build and its loopback URL. Neither path claims a connected debugger
in server-only mode.

The exact pinned machine-mode Web Server original (:131 in
`widget_preview_machine_test.dart`) passed again unchanged (2m16s).
The native integration spawns the real `incular-preview` process with
`--web-server --machine`, checks the first JSON event has that child's
PID and that the second announces the loopback URL, then fetches the
exact selected project's HTML and validates the WASM response. It also
checks that the child is still running, no scaffold was created in the
invocation directory, and the source lockfile is unchanged. The native
test passed in about 19 seconds. The PID, ordered events and HTTP 200
contract asserted by :131 now match; browser launch and debugger
attachment are separate registrations.

The pinned browser-mode machine fixture (:127) passed in real
headless Chrome. Like the Web Server variant, it validated PID,
startup URL, event ordering and HTTP 200. The native command now
passes the same sequence in browser mode. The test additionally
attaches to the browser the command actually opened without navigating
it, and reads all 680 expected WebGPU pixels from the selected preview.
Ctrl-C stops the server and browser and removes that browser's private
profile. There is no production DevTools debugging port; the native
test wrapper exposes one on loopback only for browser observation.

A later Chromium run exposed a shutdown race: its worker recreated
part of the temporary cache just after a reported successful removal.
The cleanup now rechecks after a short settling interval and retries
only that private profile. A deterministic unit test recreates the
cache after removal and checks it is removed again without touching
a neighboring file. All four focused browser unit tests passed. The
real headless browser check again painted all 680 WebGPU pixels and
exited on Ctrl-C with the profile gone. This is a native stability
check, not another upstream registration.

## Native preview bundle server

The production `PreviewWebServer` starts from a prepared build directory
and binds only to IPv4 loopback. Three focused tests exercise real HTTP
entrypoint, JavaScript module and WASM responses, MIME, HEAD, shutdown,
an absent entrypoint and a rejected asset link. Requests are exact
lookups in a bounded snapshot rather than filesystem lookups. This
adds native serving, not an automatic build or browser launch command.
The generated-host test also requests the exact custom HTML and the
compiled WASM from the production listener and verifies both bodies
before opening Chromium.

The browser packaging step now runs through `PreviewWebBundle`. It
uses the compiled host's Cargo.lock to check the installed binding
generator, then stages the generated JavaScript and WASM in an isolated
directory. A custom index is preserved byte-for-byte; when absent,
the default index loads the bindings. Source and scaffold web assets
are not rewritten. The compiled-host control exercises both a rejected
tool version and the matching tool's real WebGPU output. The selected
scaffold now builds through `CompiledPreviewWebHost`, with an explicit
offline lockfile policy and one build job. Cargo identifies the emitted
WASM by its artifact metadata, including when the Rust library and
package have different names. The integration test checks that locked
builds reject a stale generated lock without changing it, that
reconciliation never changes the app's lock, and that an already
reconciled scaffold can build locked before its real WebGPU frame is
served. `PreparedPreviewWebHost` now composes discovery, generation,
compilation and packaging with a production gallery entrypoint; the
test serves the resulting bundle and checks both cards. It also verifies
that removing a custom index restores the default rather than serving
the old copy from the cached scaffold. The HTTP-only command now uses
this production path; authored browser probes add no registration credit.

## Legacy hot reload after adding a preview file

The first run of exact upstream `widget_preview_legacy_test.dart:29`
hit the 120-second initial readiness deadline before adding the file.
The unchanged registration subsequently passed on pinned Flutter in
actual headless Chromium. It reached “Done loading previews,” wrote the
new annotated Dart file, observed the legacy change notification, and
read `myNewPreview` in the newly generated registry.

The earlier [authored offline probe](reference-probes/run-legacy-preview-add.py)
also saw the reload request and registry update. It did not establish that
the unchanged registration had passed; the exact run above does.

The Incular [live watcher comparison](upstream-preview-source-discovery.md#adding-and-removing-a-preview-while-the-browser-stays-open)
starts with no factories, adds a watched public module, and verifies that
the generated registry identifies its live factory before the successful
rebuild event. The same WebGPU tab visibly paints all 680 expected pixels.
This is a paired difference. Flutter's legacy Dart detector accepts a new
standalone source under `lib`; Incular's Cargo library requires a public
module declaration and uses native file notifications rather than Dart's
legacy analysis path.

The four focused source-scaffold tests and six watcher tests also passed.

## Recover missing generated dependency configuration

Pinned `widget_preview_smoke_test.dart:62` generated a scaffold,
deleted its .dart_tool directory, and successfully started the same
preview in Chrome again. That path requires its own package config
to be restored rather than accidentally reading the parent project's
config. The fixture passed and reached readiness; the tool emitted a
temporary incremental-file warning during teardown after readiness.

The native test deletes the generated Cargo manifest while retaining
the host entrypoint and existing preview registry. Preparation restores
the manifest without rewriting either source file. Real offline Cargo
metadata then identifies the restored host's dependency on the correct
workspace library. All four focused source-scaffold tests passed.
The recovery behavior is paired, but Dart package resolution output
and a generated Cargo dependency manifest are different contracts.

## Connect to an existing tooling daemon

The exact pinned :99 integration case passed. The fixture starts
its own DTD instance before the preview, subscribes to the scaffold
stream, and receives the real Connected event after Chrome startup.

Incular writes connection metadata for an already-configured local
transport; it does not perform the Dart daemon connection. The
original is reference-only. The native companion tests verified
that generated metadata compiles, that invalid input leaves the
previous output intact, and that writes reject linked or unexpected
managed paths instead of treating them as ordinary scaffold files.
All three focused native metadata tests passed.

## Reuse an existing DevTools server

The pinned Flutter :133 integration fixture started its own
DevTools server before the preview, then verified that the real
Chrome launch announced that same server's address rather than
creating a different one. The integration test passed. The tool
logged an asynchronous compiler error during shutdown, after the
startup assertion; this is not evidence of a clean teardown.

Incular's standalone inspector can connect to a running target,
but its preview tools do not implement this debugger-server
startup path. The original is reference-only.

## Recover the running preview after flutter clean

The exact pinned `widget_preview_smoke_test.dart:154` integration
case passed in real headless Chromium, including a fresh focused run
after the native comparison was added.
The fixture waits for the first scaffold Connected event, cleans its
disposable project, restores packages offline, and requests a hot
restart through the existing Dart Tooling Daemon. The browser logged
the new application generation and the original fixture received its
second Connected event without the preview process exiting.

The native compiled-host test keeps the first preview listener running,
deletes the generated scaffold in a disposable project, then opens
that same URL again in real Chromium. Both visits submit WebGPU work
and render the same 944 expected pixels; deleting the scaffold does
not invalidate the published snapshot.

The host then regenerates the scaffold and its own lock offline from
the same project. A changed card paints in a second compiled WebGPU
bundle published to the original listener. Navigating to the same
entry URL shows the new frame and explicitly rejects the old card
color. The original project lock stays byte-identical and the
unselected project's card never appears.

The reloadable host sends each navigation to one immutable generation
directory. The entrypoint, relative JS and WASM requests stay on that
generation even if a new bundle is published between requests. HTTP
tests check failed replacement, simultaneous availability of the
current and immediately previous generation, and retirement at the
next publication. This mode requires relative bundle references in
custom HTML. The original static-server mode is unchanged.

The opt-in CLI restart fixture sends `restart` on stdin to the same
running process after deleting its scaffold. A failed Cargo build
emits `widget_preview.restartFailed` and the old HTML and WASM remain
available. A successful second request emits
`widget_preview.restarted` with the same entry URL; the old generation
stays coherent and the new generation serves changed HTML and compiled
WASM. The original project lock is not changed. The CLI fixture checks
process and HTTP behavior separately from the Chromium frame comparison
above.

The native browser-mode comparison then restarts the real CLI after
removing the scaffold, with one Chromium tab kept open throughout.
An invalid factory leaves the old document and all 680 old WebGPU
pixels in the same tab. After a successful rebuild, that tab observes
the published generation and reloads itself without test navigation.
The new document reports its own first frame and draws all 680
expected new pixels with none in the old card color. Both the preview
PID and the stable entry URL remain unchanged. All four focused native
machine-CLI tests and the four HTTP snapshot tests passed. The
opt-in generated module uses a local HEAD check that does not download
a bundle until the published generation changes.

The original :154 is paired with a protocol difference: Flutter
requests hot restart through the Dart Tooling Daemon and observes a
second scaffold connection. Incular requests it through its CLI and
observes a new browser first frame in the original tab. Native does
not implement the Dart Tooling Daemon or claim its event schema.

## Scroll through the actual browser gallery

Flutter's production `WidgetPreviews` renders its groups in a vertical
`ListView.builder`. Incular's generated WebGPU host previously mounted
the gallery column directly. The real Chromium regression starts with a
920-pixel-tall blue preview and a small red preview below the viewport.
The first card was visible, but sending a wheel event did not reveal
any pixels of the last card.

The generated host now mounts the neutral gallery in a vertical scroll
view with its own retained controller. It keeps the gallery aligned to
the viewport width rather than letting the short gallery adopt an
intrinsic width. Without that width constraint the one-card control
lost one fully colored 20-pixel edge column (660 instead of 680 pixels).
The ordinary one-card control and the tall gallery now both render all
680 sentinel pixels in the actual CLI-launched Chromium tab; the tall
case exposes them only after the wheel input and never navigates or
loads a replacement tab. No design-system UI or additional original
Flutter registration is credited by this replay.

## Keep preview URL settings through generation changes

The reloadable listener previously dropped the entry query when it
redirected to an immutable bundle. Its browser update hook also
replaced the path without retaining the current query or bookmark.
The listener now forwards a valid query on its own generation redirect.
The browser hook carries the same tab's query and fragment only after
confirming a new generation on the same origin.

The five focused loopback tests pass; the new case checks the query
on both GET and HEAD redirects and follows it to the expected document.
The real CLI-launched Chromium restart regression seeds the theme
parameters and fragment once, then verifies the same browser target
and full address after both a failed build and a successful rebuild.
It also checks the old and new WebGPU card pixels. This is URL state
preservation, not a claim that the themed content has been applied
or an additional original Flutter registration.
