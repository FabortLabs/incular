# Source-driven widget preview discovery

Flutter's pinned widget preview integration fixture watches a running
previewer over its Dart Tooling Daemon connection. It creates, removes,
and edits marked functions and checks the new set or metadata. The
first bounded attempt at the exact added-preview LSP case reached web
compilation and Chrome startup without a result. A longer focused run
of the unchanged case passed: the reference started Chrome, detected a
new file, and reported the generated script update. Removal is
source-reviewed. The unchanged library-part and modified-preview
cases were run later; see the live gallery comparisons below.

The native discovery backend follows the public module tree beginning at
a Cargo library entry. `incular::widget_preview!` expands to a public
factory with the same `fn() -> Widget` type the generated registry calls.
Discovery parses Rust structure, not incidental identifier occurrences in
comments, strings, unrelated macros, or private modules. It records the
physical source URI and one-based line and column. A malformed,
ambiguous, or missing declared source does not return a successful
snapshot, and source outside the package is not read.

The native end of these cases exercises editor-style atomic saves with
the filesystem watcher and passes the current discovery result into the
real registry generator. Add, rename/title change, and removal cannot
leave the old factory in the generated source. Nested public modules
exercise multi-file discovery, not Dart's `part` semantics. These are
partial counterparts: the tests stop at generated source, rather than
compiling and reloading a live previewer through LSP and verifying the
remote preview service. The scanner intentionally does not resolve
macro aliases, reexports, or conditional compilation. Literal Rust module
paths have separate authored coverage below.

Validation: four focused discovery and filesystem watcher cases passed.
A standalone facade test with no default features also compiled and
called both forms of the macro and confirmed that each returned a Text
widget.

## Publication before reload

The native source backend now plugs into the actual preview reload
coordinator. A test starts from a clean registry, creates a public
module outside the usual `src` directory, receives the real native
filesystem event, and observes the new title and factory in the
generated registry before the connected execution gate delivers
`HotReload`. A malformed follow-up query leaves the previous bytes
and queues no operation. A corrected title is published before the
next reload, a Cargo package rename refreshes the registry before
`HotRestart`, and removing the module produces an empty registry.
The 21 focused native scaffold, reload, and execution-gate tests
passed.

This verifies the filesystem-to-registry-to-reload-request path, not
completion of native host recompilation or appearance of the widget
in a live window.

## Follow a moved custom Cargo library without restarting the watcher

An authored native test changes the manifest atomically from
`custom_a/lib.rs` to `custom_b/lib.rs`. The old implementation
published the new registry and requested `HotRestart`, but the running
watcher and reload coordinator still admitted only the old path.
Neither a direct lookup nor a real filesystem edit found the new
preview.

A successful metadata refresh now publishes one shared routing
snapshot with the new registry. Source events and inspection recheck
that snapshot when their serialized request can run. The native
watcher installs the updated directories, removes retired ones, and
issues its normal rescan notification to cover the handoff interval.
A malformed manifest leaves the last good scope in force.

The test observes the new title before `HotRestart`, edits the new
source through the live watcher, and checks the changed title before
`HotReload`. An edit in the old directory does not request a reload,
while conventional source paths stay watched. All 42 focused tests
across source scaffolding, discovery, reload, IDE, and watcher
passed. This is native authored coverage only; it does not claim the
Dart browser restart original or compilation of the new host.

## Workspace members added without editing Cargo.toml

Cargo can add a package through a workspace member glob such as
`members = ["members/*"]`, without changing the root manifest.
The watcher used to listen only to packages already returned by
metadata. Moving a complete new package into that glob produced
no update and left its preview absent. See [Cargo's workspace
membership rules](https://doc.rust-lang.org/cargo/reference/workspaces.html#the-members-and-exclude-fields).

The source host now uses the manifest's glob prefixes as watch
hints. Ordinary fixed-depth globs watch candidate locations,
not the whole repository recursively. Only eligible additions
or removals request a metadata refresh. Cargo still decides
which packages belong to the workspace. Once a candidate is
registered, its ordinary source watches take over. The
generated scaffold and registered target directories keep
their exclusions, and linked paths cannot add a new scope.

A real Linux watcher test added a package by renaming a complete
directory, then edited its newly registered library, moved the
package out, and added it again with the manifest arriving
first. The incomplete package preserved the previous registry;
creating its source triggered a retry and published the recovered
preview. A complete excluded package did not request a restart.
The test checks the actual generated Rust while the connected
execution gate delivers HotRestart or HotReload. This is authored
native workspace behavior, not a Flutter registration or a live
browser startup claim.

All 38 focused native checks passed. The watch-only and
discovery-only feature profiles also compiled independently.


## Unconditional Rust module paths

Rust authors can put a public module in a file with a different name
using `#[path = "..."]`. The previous scanner skipped those modules
entirely, so their real factories never appeared in the preview gallery.
Discovery now follows literal paths using Rust's rules for file and inline
modules. It reports the declared import path and the actual file's source
location, and still rejects cyclic modules and paths outside the package.

The focused fixtures compile and invoke the generated registry for seven
different module and directory combinations. A native filesystem watcher
also verifies that atomic saves in an explicitly located module add, edit,
and remove its factory. The real Cargo host built the selected project's
factory through its declared import and mounted it in the preview gallery.

The native watch scope also follows explicitly located files outside the
usual source directories. Watch routes admit only the files the scan found,
not unrelated files beside them. A missing replacement preserves the previous
registry, then the watcher retries when the new file arrives. The integration
test uses atomic replacement, creation of two previously missing directories,
and removal/restoration of the new file. It checks that the active registry
changes before the native reload request, and that a retired file stops
triggering updates. These are authored counterparts to Flutter's multi-file
discovery, not additional Flutter registration matches.

## Automatic publication in a running WebGPU gallery

The unchanged Flutter 3.50.0
`widget_preview_detection_test.dart:236` passed in headless Chromium.
It starts the live gallery, adds a Dart library and part, sees the
reload triggered by that part, and resolves `myPartPreview` through
the running preview service. The native comparison below confirms
the analogous late-loaded Rust module's public factory `card`.
Rust uses native filesystem notifications and a generated registry;
it does not claim to implement Dart LSP or the Dart Tooling Daemon.

A real `incular-preview start --machine` process with the native watcher
enabled starts with no previews and no stdin restart control. A new
public module declared with `#[path]` appears in the generated registry
under its real source URI and function name. It also appears in the
original browser tab without a manual refresh, at the same entry URL.
Headless Chromium with Vulkan-backed WebGPU records one submitted frame
and all 680 expected preview pixels.

A broken edit reports failure and preserves the same served WASM, tab,
and pixels. An editor-style atomic save updates both the preview name
and the widget's 680 pixels, without leaving any of the previous color.
Removing the declaration gives an empty gallery with no stale card.
The source watcher and web builder run serially, and byte-identical
bundles do not make open tabs reload. This is a rebuild of the
WebGPU gallery, not an in-place application-state hot reload.

Ctrl-C closes the loopback listener and the browser promptly even when
the watcher has begun a second build; the CLI then waits for its own
Cargo job so it does not leave an orphan.

## Editing a published preview name

The unchanged Flutter 3.50.0 `widget_preview_detection_test.dart:161`
passed in headless Chromium. Editing an existing preview annotation
notifies the running preview tool and changes the entry name to
`Updated` without adding a duplicate. The native live-browser
fixture has the same result after an atomic file save: one entry
remains, the generated registry exposes the new `Edited preview`
name, and the old name is absent. The same tab also paints the
updated 680-color-pixel card without stale pixels. This pairs the
observable metadata update, not Flutter's Dart-specific transport.
