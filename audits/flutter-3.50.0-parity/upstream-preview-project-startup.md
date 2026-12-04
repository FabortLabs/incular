# Preview project startup

## Refreshing the host's custom web files

The unchanged `widget_preview_test.dart:602` passed on pinned
Flutter 3.50.0. It starts the previewer twice. The first startup copies
the custom index and `stale.js`; the second retains the exact index,
copies `new.js`, and removes the old file. It records two launch timing
events through Flutter's stubbed host.

Incular's explicit web startup preparation now performs that copy
while assembling the source registry. The mounted project fixture
prepares twice and checks the same file bytes and deletion. Native
preparation alone does not copy web assets. A linked source entry
returns a typed asset error and leaves the old script tree and registry
intact, rather than publishing the new registry with old web files.

All 20 focused native project, registry, and asset tests passed.
This pairs the complete preparation comparison as a difference:
Incular does not run Flutter's browser launcher or emit its timing
events for the two preparations.

## Validating and resolving the project directory

The three pinned negative registrations at :436, :446, and :456
passed. The native project resolver rejects a missing requested path,
more than one directory argument, and an existing directory without
a project manifest. The typed errors identify the same failure stages,
and none of those cases writes any files, starts the preview host, or
requires Cargo to inspect a project.

A valid selection uses Cargo's own read-only, offline workspace
resolution. When invoked from `my_app`, the real generated scaffold
lands at the workspace root and is not created in the member. An
explicit relative directory with spaces resolves to its own package
rather than the invocation directory. Discovery does not create a
scaffold or lockfile. The unchanged workspace launch at :499 passed.
The native compiled host starts from the workspace member, paints its
factory's color, and produces a scaffold only at the workspace root.
This is a paired difference because the Rust host does not start
Flutter's browser or use Flutter's clean command. Five native resolver
tests and six adjacent asset tests also passed.

## Analyzer readiness and startup errors

Pinned :404 and :654 passed after SDK cache preparation. They cover a
failed workspace preview lookup and waiting for analysis before launch.

The native startup gate waits for analysis, then requests a workspace
snapshot, then runs the host callback once. A controlled barrier
confirms neither snapshot lookup nor the host runs early. A failed
snapshot query produces a recoverable error that names the analyzer
and never runs the host callback. The focused retry then launches once
with the new snapshot, without registering another transport listener.
These are paired differences: Incular waits on its supplied transport,
does not run Flutter's Dart Tooling Daemon, and does not emit Flutter's
launch-timing event. The retry assertion is an additional native control.

## Preparing source factories at startup

The pinned command tests at lines 554, 579 and 683 check Flutter's
first-run scaffold without a prior `.dart_tool` directory and its
placement for an implicit project. The six generated-source tests at
lines 737, 793, 853, 905, 937 and 973 cover default project selection,
the working directory, and a supplied directory using either the
LSP-backed path or legacy source discovery. They compare the emitted
Dart registry and check launch timing.

Incular's `PreviewProject::prepare_source_scaffold` now uses Cargo's
offline metadata to resolve the actual library entry files, including
a custom Cargo library name and path. It generates the workspace's
Cargo inputs and `src/generated_previews.rs` inside `.widget_preview`.
The focused native cases create independent default and explicitly
selected projects and assert that the corresponding registries contain
different real factories and source links. A workspace-member case
locates its custom library and excludes a binary-only factory. First
use needs neither a build directory nor a lockfile. Reopening unchanged
input preserves the generated files, an invalid edit retains the last
valid registry, and dropping all factories emits an empty registry.
The generator refuses to write through a symlinked source directory.

For most remaining calls these are partial counterparts. The caller
owns the host build and launch. The compiled-host comparison below
covers the exact CWD and explicitly selected LSP registrations.

The exact supplied-directory legacy registration (:973) passed after
SDK cache preparation. The native source scanner's compiled host also
selects the supplied library instead of the invocation directory and
paints the selected factory. The Rust macro/source scanner and Cargo
host replace Dart source discovery, generation, and launch telemetry;
the two startup contracts are a paired difference. Other unpaired
registrations were inspected in source. All 14 focused native scaffold,
startup, and watcher tests passed.

### Compiled generated Cargo hosts

The focused native smoke starts four real Cargo hosts: a standalone
project selected from the current directory, a different project selected
explicitly, an empty project, and a workspace selected from its member.
They start without the project's `target` or `.widget_preview` directory
and leave the project's `target` absent. A host launched from a member
uses only the root scaffold. Generated registries invoke the selected
project's real factory and paint the expected color. With no factories,
the mounted gallery paints glyphs and exposes a single “No previews
detected” label and a documentation link in its accessibility tree.
These are headless hosts, not browser launcher tests.

A first build previously had to resolve the host from scratch even when
the project had pinned dependencies. In this environment that failed on a
yanked version that the project's existing lock allowed. A missing host
lock is now seeded from the workspace's regular Cargo.lock. The host can
add its own packages to the inherited selection; later preparation never
overwrites the host's lock or edits the project lock. Deleting the host
lock permits reseeding, and linked locks are not followed.

The selected native project and source-scaffold tests and the compiled
smoke passed. The unchanged pinned cold start without `.dart_tool`
(:554), first scaffold creation (:579), and implicit current-directory
start (:683) passed too. These are paired differences: the Incular host
creates its scaffold, starts without a previous project build and
handles an empty registry, but its preparer does not run Flutter's CLI
or emit its launch-timing event.

The unchanged pinned :793 and :853 both passed after restoring the
SDK packages and the previewer's Pub dependencies. They verify
generated Dart source and a single launch-timing event with a stubbed
device. The real native generated hosts compile and mount the correct
factory for the same two project selections. Incular's preparer does
not emit Flutter's launch-timing event or implement its LSP transport.
Both are paired differences, not end-to-end browser-launch matches.

### Preserve local SDK feature selections

A local workspace crate with the same name as a host dependency used
to replace its entire manifest entry. A browser host could lose
`default-features = false` and its explicitly requested web feature.
The dependency writer now changes the source to the local path without
discarding the template's directly declared feature options or version.
A same-key alias for a different package fails before replacing the
existing manifest.

The regression compiles and runs a generated Cargo host with a
local SDK that exposes a function only if the web feature is enabled
and the desktop default is disabled. A second real path dependency
also resolves and executes. The exact native dependency, project,
and scaffold targets passed 16 checks, plus the actual two-host smoke.
This is not a browser renderer test.

### CLI startup with a local timing sample

The pinned originals :737 (LSP, explicit project), :905 (legacy,
explicit project), and :937 (legacy, current directory) passed unchanged.
They verify the generated registry and one startup timing event through
the mocked device launcher.

The real Incular CLI now reports one local `startupMillis` value on
`widget_preview.started`. It measures startup through publication of the
servable WebGPU bundle and the requested browser launch, not the browser's
first rendered frame. It does not transmit timing analytics or repeat a
startup sample on restart.

Both native startup controls compile their selected project's registry
and launch a real Chromium tab, one with the project supplied explicitly
and one from that project's working directory. Each checks the selected
custom library's `cards::card` factory, the serving URL, one monotonic
startup sample, and the actual WebGPU pixels rendered from that factory.
The unselected directory and source lockfile stay untouched.

These are paired differences: Incular uses its Rust scanner for both
project selections rather than Flutter's separate Dart LSP and legacy
paths. Its timing is local machine output; it does not emulate the Dart
analytics event or device framework.
