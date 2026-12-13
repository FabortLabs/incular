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

That initial comparison stopped before browser launch. The live test
below covers all generator-owned build inputs in Incular's browser
scaffold. The unrelated earlier disabled-web startup attempt timed out
in dependency setup; this verification does not count that attempt.

## Damaged generated files in a running browser preview

A focused CLI-launched Chromium test left the SDK, project and
template fingerprints unchanged but damaged all three owned files:
the scaffold Cargo.toml, its WebGPU entrypoint, and the registry.
Before the fix the restart still used the damaged manifest and
failed while parsing TOML. The original WebGPU gallery and its
pixels remained available.

Preparation now checks the bytes of the generated Cargo manifest
as well as the inputs. The stored fingerprint covers the exact
output the generator produced. Older metadata without an output
fingerprint is refreshed once. A same-length edit is detected,
unchanged files keep their original modification times, and a
repair does not overwrite an existing Cargo lock. The entrypoint
and registry already compared their contents directly.

The real restart test restores all three files byte for byte,
keeps the previous browser generation intact, and paints all 680
updated preview pixels in the original WebGPU tab. The native
project, scaffold, and dependency targets also passed (22 focused
tests).

This pairs a difference. The pinned smoke fixture checks its
checked-in scaffold against all shipped Flutter templates and
fails on drift. Incular owns a different Cargo/WebGPU scaffold and
repairs its generated files during preparation rather than
expecting the user to update them. User-owned browser input files
remain separate from those generator-owned outputs.
