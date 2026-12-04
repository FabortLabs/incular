# Source-driven widget preview discovery

Flutter's pinned widget preview integration fixture watches a running
previewer over its Dart Tooling Daemon connection. It creates, removes,
and edits marked functions and checks the new set or metadata. The
first bounded attempt at the exact added-preview LSP case reached web
compilation and Chrome startup without a result. A longer focused run
of the unchanged case passed: the reference started Chrome, detected a
new file, and reported the generated script update. The removed,
modified, and library-part cases are source-reviewed.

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
