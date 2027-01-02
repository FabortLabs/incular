# incular-devtools

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Opt-in diagnostics transport and runtime command bridge. |
| API class | bridge; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Implementation integration; not application widget vocabulary. |

The target-side DevTools agent for Incular applications.

This crate owns the opt-in localhost transport used by the standalone
`incular-devtools` application: target discovery, session authentication,
bounded command and telemetry queues, and protocol message routing. It keeps
network I/O off the UI thread and exposes only the typed protocol boundary to
the runtime.

Enable DevTools through the facade feature and launch the UI from the
workspace:

```text
cargo run -p incular-devtools-ui
```

The agent is intended for local development and diagnostics, not production
remote control. See the repository README and `examples/` for application
integration examples.

## Inspect an app running in a browser

From the repository, run:

```text
cargo run -p incular-cli -- run web -p incular-counter-example --devtools
cargo run -p incular-devtools-ui
```

The debug site's top-level localhost page opens an outbound WebSocket to the
CLI's IPv4 loopback relay. Choose that app in the ordinary DevTools session
picker. The CLI registers its own process ID, not the browser's, and removes
the registration when the page disconnects. A new page replaces the old page
and ends its sessions; ordinary single-client authentication, busy errors,
takeover and telemetry limits apply. No token appears in the page URL, HTML
or console: the page obtains fresh per-run credentials via a same-origin POST,
and the relay checks both the matching origin and its random subprotocol token.
This is local development, not a public remote inspector. The release browser
build rejects the DevTools feature.

Inspector, frame/diagnostics, screen summaries and the redacted error history
use the existing target protocol. Browser automation operations that require
a synchronous simulation loop or screenshot capture return `Unsupported`
rather than block the browser event loop. As on native, only authenticated
local DevTools can negotiate richer diagnostics; automation remains strict.
Stop the CLI to close the relay. This flag applies to `run web`,
not `hot-run web`.

## Inspect Android and iOS simulators

From the repository:

```text
cargo run -p incular-cli -- run android -p incular-counter-example --devtools
cargo run -p incular-cli -- run ios -p incular-counter-example --devtools
cargo run -p incular-devtools-ui
```

Select the connected Android debug device/emulator (use `--device` when
several are connected), or boot one iOS simulator on macOS. Keep the CLI
running; `--no-logs` suppresses app output but keeps the DevTools lifetime
connection alive. Ordinary mobile runs and release builds do not start an
agent. A physical iPhone USB tunnel is not supported by this command.

The CLI delivers a one-shot, expiring credential in the app's private
directory, never in launch arguments, environment variables, or logs. The
app binds an OS-assigned IPv4 loopback port and returns a nonce-matched
readiness record. Android forwards only an explicitly local ADB endpoint
(`tcp:localhost:<host-port>`); custom remote ADB servers are unsupported. The iOS
simulator shares the Mac's loopback and the CLI uses
`simctl get_app_container` with the OS-provided app sandbox home. Local
discovery and the displayed routing PID both identify the CLI, not a remote
phone PID. The app retains the same target Hello, strict/local diagnostics,
session takeover and bounded command/telemetry queues as desktop.

The separate authenticated CLI lease is not a DevTools client slot. Closing
it stops the target and cleans up its inspector, subscriptions and
overlays, including if the CLI crashes. Ctrl-C removes this session's
private discovery record and the exact Android forward. A forcibly killed
CLI cannot remove an ADB server-owned forwarding record; the app's
listener still shuts down and dead CLI discovery is discarded. An Android
app may remain open after its diagnostics stop. Use a new debug run to
re-enable them.

## Widget previews in a browser

Build the preview command with the `preview-discovery` feature. From a Cargo
project, `incular-preview start` builds the project's WebGPU gallery and opens
Chrome, Chromium, or Edge with an isolated temporary profile. Use
`--web-server` to print the loopback URL without opening a browser, or
`--headless` to start the browser without a window. Pass one project directory
to select a different project. Press Ctrl-C to stop the preview.

Factories in public modules with unconditional literal `#[path = "..."]`
are discovered within the Cargo package. The native watcher follows these
declared files even outside `src/`. A missing file does not replace the
last good registry; restoring it can trigger discovery again.

Build with `preview-discovery,preview-watch` to enable automatic rebuilds in
the browser and server-only modes. A successful Rust source or Cargo manifest
edit updates the existing tab and keeps the entry URL stable. Failed builds
leave the current page in place. Use `--no-watch` for one build, or
`--restart-on-stdin` to let another program choose when to rebuild (`--watch`
enables automatic updates alongside it).

The command requires the Rust `wasm32-unknown-unknown` target and a
`wasm-bindgen` executable matching the generated Cargo.lock. It uses one
build job and never changes the source project's lockfile. The default
(`--offline`) requires preview dependencies in the Cargo cache. Use
`--online` on a cold cache to let Cargo fetch dependencies for the generated
preview; this does not override Cargo's own network settings. The chosen
mode applies to rebuilds as well as startup. Source discovery stays offline.

Use `--target-dir` to reuse a cache, `--locked` to forbid changes to the
generated lockfile, or `--host-manifest` to point the host at a local
framework checkout or local dependency patches.

With `--machine`, stdout emits newline-delimited JSON arrays with one event
per line: `widget_preview.initializing` contains `params.pid`, and
`widget_preview.started` contains `params.url`, `params.previewCount`, and
`params.startupMillis` once the server is reachable and the browser, if
requested, has been launched. The duration is local to this command and is
reported once; restarts do not send it again.
Server-only mode does not launch a browser. The startup event does not wait
for a GPU frame.

To rebuild without changing the entry URL, start with
`--restart-on-stdin` and send a line containing `restart` on standard input.
The listener keeps serving the last successful build while Cargo runs. On
success, an open tab using the generated `app.js` module reloads itself,
and the original entry URL still opens the current build. Custom HTML in
this mode must use relative bundle URLs.

In machine mode, `widget_preview.restarted` reports the unchanged
`params.url` and the new `params.previewCount`. `widget_preview.restartFailed` reports that URL and
`params.error`; the last successful build stays available.

For host-local machine preferences, add `--preference-file PATH` to
`--machine`. Choose an application-data file outside the generated scaffold
so rebuilds cannot remove it. Once `widget_preview.started` arrives, the
process that owns stdin can send one JSON request per line:

```json
{"id":1,"method":"setPreference","params":{"key":"brightness","value":"dark"}}
{"id":2,"method":"getPreference","params":{"key":"brightness"}}
```

Look for `widget_preview.preferenceResponse` on stdout. Its `params`
include the request ID and either `result` or `error`. A null value
removes a setting; leaving out `value` is an error. Reads return a
string or boolean, with error code 200 for an unset key. The caller-owned
pipe can also carry the existing `restart` command when enabled. Web
clients cannot read or write preferences through the HTTP listener.

With both `--machine` and `--restart-on-stdin`, clients may also send
`{"id":3,"method":"hotRestartPreviewer"}`. The correlated
`widget_preview.controlResponse` acknowledges queueing, not completion.
The rebuild still reports `widget_preview.restarted` or
`widget_preview.restartFailed` separately. Repeated requests share one
pending rebuild, and plain `restart` lines remain supported.
