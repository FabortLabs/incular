# Source-driven widget preview discovery

Flutter's pinned widget preview integration fixture watches a running
previewer over its Dart Tooling Daemon connection. It creates, removes,
and edits marked functions and checks the new set or metadata. The
first bounded attempt at the exact added-preview LSP case reached web
compilation and Chrome startup without a result. Subsequent focused runs
of both unchanged LSP cases passed: the reference started Chrome, found
a newly written file, and, in the removal case, published the empty set
after the file was deleted. The library-part and modified-preview
comparisons are also documented below.

The native discovery backend follows the public module tree beginning at
a Cargo library entry. `incular::widget_preview!` expands to a public
factory with the same `fn() -> Widget` type the generated registry calls.
Discovery parses Rust structure, not incidental identifier occurrences in
comments, strings, unrelated macros, or private modules. It records the
physical source URI and one-based line and column. A malformed,
ambiguous, or missing declared source does not return a successful
snapshot, and source outside the package is not read.

The initial native comparison exercised editor-style atomic saves with
the filesystem watcher and passed the current discovery result into the
real registry generator. Add, rename/title change, and removal cannot
leave the old factory in the generated source. Nested public modules
exercise multi-file discovery, not Dart's `part` semantics. This first batch stopped at generated source rather than compiling and
reloading a live previewer. The later browser comparison closes that
verification gap for Incular's native watch path. The scanner intentionally does not resolve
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


## Adding and removing a preview while the browser stays open

Both unchanged Flutter 3.50.0 registrations in
`widget_preview_detection_test.dart` passed in headless Chromium. The
addition at :42 writes `lib/new_preview.dart`, observes a reload listing
that script, and waits for a nonempty Dart preview service. The removal
at :87 first adds `lib/remove_preview.dart`, waits for it to appear,
deletes the file, observes a reload with no scripts, then queries and
gets an empty set.

The Incular CLI starts with an empty gallery, then receives a real
filesystem watch event when a Rust file and its public module declaration
are added. The live CLI reports one entry, its generated registry records
the correct source and factory, and the original Chromium tab paints all
680 expected pixels without test navigation. Replacing the declaration with ordinary Rust
code publishes zero registry entries and the same tab paints the empty
gallery without the previous pixels. These checks run through the
generated host, not a registry or event-name-only test.

Both registrations are paired differences. Flutter discovers a standalone
Dart source file under `lib` and reports through LSP and the Dart Tooling
Daemon. Incular only discovers public modules reachable from the Cargo
library and watches files directly. Removing a Rust file while keeping
its now-invalid module declaration is not equivalent to a successful
preview removal; a failed build retains the last good browser bundle.

## Repairing a moved library after a parse error

The native watcher fixture changes Cargo's custom library path from
`before/lib.rs` to `after/lib.rs`, which initially has malformed Rust.
The failed scan preserves the previous registry and sends no restart.
Before the fix the new file was outside the last-good watch scope,
so saving a syntactically valid replacement could not trigger recovery.

A failed manifest scan now adds just its unreadable or unparseable
source as a temporary recovery watch. The previous source routes
remain in place. A real filesystem edit to the replacement retries
Cargo metadata, publishes the new factory, and requests one hot
restart without another manifest edit. The recovered scope replaces
the temporary watch and releases the retired directory. Typed source
errors still surface; the change does not treat invalid content as a
successful rebuild.

All 19 focused Rust discovery, change routing, and native watcher
tests passed. The fixture uses Cargo and a native filesystem watcher;
it does not claim equivalence to a Dart manifest or a browser render,
and adds no original Flutter registration credit.

### Recovery when the directory does not exist yet

The second filesystem case initially has no destination directory.
It moves a fully populated directory into that position in one rename.
The watcher detects the watch-plan change and requests a rescan,
which the preview loop treats as a metadata refresh. No standalone
event for the file or further manifest write is necessary. Only the
recovered metadata requests a restart.

The temporary retry admits source files inside the workspace and
outside the generated scaffold. A focused routing test rejects both
an outside path and a generated path before checking the valid source.
All 20 focused watcher and source integration tests and the additional
scope test passed.

### Recovery from two conventional module candidates

The moved library may temporarily contain both `cards.rs` and
`cards/mod.rs`. The scanner still reports that ambiguity and keeps
the last-good preview. Previously neither deletion could trigger
another manifest scan once the root had moved. The recovery watch
now includes both conflicting files, not the entire new directory.
Removing either candidate is observed by the real watcher; the
remaining module produces the registry and one hot restart.

All 21 focused integration tests and the separate watch-scope test
passed. No original Flutter registration is added by this Rust
module-resolution control.

### Recovery when a missing module uses the other conventional filename

The moved library declares `pub mod pages;` before either conventional
source file exists. Creating `pages/mod.rs` instead of `pages.rs` now
retries the pending manifest, registers the recovered nested factory,
and requests a restart. The old scope originally subscribed only to
the flat path named in the read error. The alternate comes from the
actual module search; an explicit Cargo library path does not invent
a second filename to watch.

The authored native regression observes the filesystem event and
checks the generated module import and recovered factory. All 22
focused preview integration tests and the separate watch-scope test
passed. This is native coverage, not a new Flutter registration.

### Repairing readability without writing the source again

A moved library can fail because its new source is unreadable. A real
nonprivileged Linux fixture restores read permissions without changing
the bytes. Its metadata-only filesystem event now restarts the preview
and publishes the repaired library. The same metadata operation on an
ordinary last-good source does not trigger a rebuild. The watcher only
accepts an applicable permissions notification for a pending retry
file; this does not turn on general attribute-event rebuilds.

The test ran as a nonprivileged user rather than skipping the permission
assertion. All 23 focused integration tests and the separate scope test
passed. No original Flutter registration was added.
