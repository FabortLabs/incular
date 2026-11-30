# Widget preview template reuse and recovery

The pinned `dev/integration_tests/widget_preview_scaffold/test/template_change_detection_smoke_test.dart:13`
passed using unchanged fixture and template files in their expected
relative layout. The fixture excludes the package manifest from its
file comparison; a minimal offline test manifest supplies the runner.
Flutter compares every shipped scaffold file with its template.

The native counterpart prepares a real Cargo scaffold in a fresh
project without a build cache. It preserves unchanged generated
files, incorporates a changed host template, and recreates a missing
generated Cargo manifest. Invalid template input preserves the old
files. A symlink fixture also confirms that an unrelated project is
never written through the preview path. All 14 focused native
scaffold, metadata, and dependency tests passed.

This remains partial: the new host entry point checks the Cargo host
manifest and its input fingerprint, not every source or browser asset
in the Flutter scaffold. It does not launch the previewer. The separate
pinned tooling attempt for disabled web and no web target reached
dependency setup for the first case but timed out before a result; no
launch-outcome credit is claimed for that run.
