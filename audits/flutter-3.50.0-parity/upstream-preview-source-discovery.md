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
aliases, reexports, custom module paths, or conditional compilation.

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
in a live window. Watch topology changes, such as moving a custom
library entry to a new directory, require rebuilding the router.
