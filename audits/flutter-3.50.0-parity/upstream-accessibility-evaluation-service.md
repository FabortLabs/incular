# Flutter-shaped accessibility evaluation requests

All eleven pinned registrations in
`widgets/accessibility_evaluations_service_extension_test.dart` passed.
The native counterpart calls the mounted Runtime with the same
`type` and string parameters and serializes the result envelope:
`{"result":[{"nodeId":"…","message":"…"}]}`. IDs are the same retained
IDs used by native semantics inspection; an empty result is an
actual empty array. A 40-pixel target fails at 48 and passes at 32.
An unlabeled 48-pixel target receives a label finding.

Missing type, unsupported type, missing parameters and malformed
numbers remain distinct. The command accepts the same three rule
names as the pinned callback; the other rules remain separately
available rather than being silently accepted by this interface.
Invalid input is rejected before capture is required.

Text contrast can return a finding from an actual WGPU frame of the
mounted view. That comparison is partial: the native caller supplies
the capture, while the Flutter callback obtains its image internally.
The Incular method is a direct native request interface, not a
Dart VM service registration.

Seven focused runtime JSON/request checks and four WGPU contrast checks passed.
