# Source-driven widget preview discovery

Flutter's pinned widget preview integration fixture watches a running
previewer over its Dart Tooling Daemon connection. It creates, removes,
and edits marked functions and checks the new set or metadata. The
attempt to run the exact added-preview LSP case here reached web
compilation and Chrome startup but produced no completed result.
The removed, modified, and library-part cases are source-reviewed.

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
