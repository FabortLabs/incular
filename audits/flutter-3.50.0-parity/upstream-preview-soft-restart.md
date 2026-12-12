# Soft restart of a single preview

The exact pinned `soft_restart_test.dart`:18 case passed. The
mounted neutral “Hot restart” button requests a local restart. The
next painted frame replaces the preview with a placeholder at its
last measured size. A post-frame callback requests a rebuild and the
following frame mounts a fresh subtree. The focused test observes
the true/false lifecycle, sees the text leave and return, and
verifies that the element identity changes and construction runs
again. Another mounted preview keeps its identity throughout.

Repeated requests before the placeholder frame coalesce. This is
not a restart of the preview process or an IDE connection. One
focused and five adjacent native preview tests passed.

## Stateful theme boundary

The pinned scaffold mounts the resolved theme beneath the restart boundary
and keeps the media/brightness override above it. The earlier native
controls fixture composed those pieces in the reverse order with respect
to a caller's theme: it could discard the preview leaf while leaving theme
state alive. Use `Preview::compose_with_restart` to build the preview
content and theme together, while retaining the outer media and localization
scopes. Interactive brightness changes still update without remounting.

The authored `reference-probes/scaffold/preview_themed_restart_reference_test.dart`
and Incular's mounted counterpart select dark mode using the actual button,
then press local restart. Both verify that the theme and leaf stay mounted
during a brightness change, are disposed for the single same-size
placeholder frame, and return with fresh state while dark mode and the
unrelated element remain unchanged. The original and authored Flutter
tests passed, as did both native restart tests and all nine adjacent
preview control tests. This extends the existing comparison rather than
adding another upstream registration.
