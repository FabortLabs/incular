# Preview project startup

## Refreshing the host's custom web files

The original at
`packages/flutter_tools/test/commands.shard/permeable/widget_preview/widget_preview_test.dart:602`
starts the previewer twice. The first run copies the project's custom
`index.html` and `stale.js`. After editing the project, the second keeps
the custom index, removes the old script and copies `new.js`. The pinned
runner reached the case and completed dependency setup, but the full
preview start did not finish within 100 seconds.

Incular's scaffold preparation exposes the matching file operation
through `PreviewManifest::sync_host_web_assets`. The paired native file
scenario verifies both snapshots, including exact script bytes and
the retained index. Additional controls check the default scaffold
when there is no host directory, nested binary assets and stale
directories, overlap with the project, symlinks, and unmarked output.
Copies are staged before replacing the existing generated directory.
A failed copy leaves the previous output and the project intact.

Six native asset tests and five adjacent manifest tests passed.
This is partial coverage: it verifies the actual file operation,
not a complete Incular preview start or Flutter launch timing.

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
scaffold or lockfile. The workspace launch registration at :499 is
partial: native verifies the actual location and scaffold creation,
not end-to-end preview startup. Five native resolver tests and six
adjacent asset tests passed.

## Analyzer readiness and startup errors

Pinned :404 and :654 describe a failed workspace preview lookup and
waiting for analysis before launch. The exact runner reached :404 and
finished dependency setup, but timed out before completing the preview
start; it did not reach the second test. The separate pinned :499 run
likewise reached dependency setup and timed out before final startup.

The native startup gate waits for analysis, then requests a workspace
snapshot, then runs the host callback once. A controlled barrier
confirms neither snapshot lookup nor the host runs early. A failed
snapshot query produces a recoverable error that names the analyzer
and never runs the host callback. Twelve focused IDE tests passed.
These are partial checks of the startup stages, not a complete
previewer launch or launch-timing comparison.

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

These are partial counterparts. The caller owns the host build and
launch; they do not assert Flutter's Dart code generation, LSP
transport, browser startup, or launch timing.

The exact upstream supplied-directory LSP registration (line 853)
passed against the pinned checkout. The same focused run reached the
supplied-directory legacy registration (line 973) and reached its
overall time limit before reporting a result. The other registrations
were inspected in source. All 14 focused native scaffold, startup, and
watcher tests passed.

### Compiled generated Cargo hosts

The focused native smoke creates two separate Cargo applications with
custom library names and source paths. The generated current-directory
and explicitly selected hosts each compile and run with real Incular
widgets. The generated registry invokes the right project's factory and
the mounted gallery emits the expected colored drawing in the frame.
This is a headless host comparison, not a browser launcher or a string
inspection in place of running the generated code.

A first build previously had to resolve the host from scratch even when
the project had pinned dependencies. In this environment that failed on a
yanked version that the project's existing lock allowed. A missing host
lock is now seeded from the workspace's regular Cargo.lock. The host can
add its own packages to the inherited selection; later preparation never
overwrites the host's lock or edits the project lock. Deleting the host
lock permits reseeding, and linked locks are not followed.

The selected native project and source-scaffold tests and the compiled
smoke pass. No further Flutter registration is counted from this
authored case alone.
