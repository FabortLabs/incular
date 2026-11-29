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
