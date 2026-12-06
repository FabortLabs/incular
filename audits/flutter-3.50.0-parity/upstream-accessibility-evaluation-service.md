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

The initial text-contrast comparison supplied a captured WGPU frame
from the caller. The follow-up below removes that requirement. The
Incular method remains a direct native request interface rather than a
Dart VM service registration.

Seven focused runtime JSON/request checks and four WGPU contrast checks passed.

## Text contrast captures the retained view

Pinned `:116` passed unchanged. Native testing now invokes a single
accessibility evaluation request on its mounted view and WGPU renderer.
The request validates arguments first and captures the current retained
compositor root itself at one pixel per logical unit; callers neither
insert a `RepaintBoundary` nor supply image bytes. Invalid requests and
semantic-only rules never ask the renderer to rasterize.

The native view matches the reference's centered 14px light-gray text on
white. A genuine 800×600 WGPU readback at a configured 2× device scale
produces one contrast finding with an actual retained semantic node ID.
Changing that same mounted view to black text, then completing its frame,
makes the result empty. The capture does not cause a build, layout, paint,
or presentation of a new application frame. A request before initial
paint or after invalidation is rejected without readback, and a renderer
returning mismatched dimensions is rejected rather than sampled.

This pairs :116 with an interface difference. Incular's renderer-backed
native testing request uses the painted view; Flutter reaches its view
through the Dart service extension. Native surfaces outside the retained
compositor are not captured.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/accessibility_evaluations_service_extension_test.dart \
  'accessibilityEvaluations service extension returns violations for MinimumTextContrastEvaluation'
cargo test --locked --offline -j1 -p incular --no-default-features \
  --features vulkan --test flutter350_accessibility_contrast_pixels -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_accessibility_evaluation_service -- --test-threads=1
```

An extra native control alternates two mounted views on one WGPU renderer.
The views share the same text label and logical extent but use different
DPRs and opposite contrast outcomes. Returning to either view reproduces
its own result without a new widget frame or sampling the other view.
All six focused Vulkan contrast tests, six runtime request checks, and
eleven adjacent retained capture checks passed. This extra native control
adds no original registration credit.

The authored pinned `multi_view_contrast_test.dart` uses a primary and
auxiliary view with the same logical extent and different DPRs. With the
same wide text label in both views, Flutter reports the low-contrast
primary node once, but reports the low-contrast auxiliary node twice
when the colors are exchanged. Both auxiliary findings refer to the
same actual semantics node. Giving the views distinct labels produces
one finding in both placements. The capture combines two framework
views in the test engine, not two OS windows. Native evaluation scopes
matching to the requested retained view and does not duplicate this
finding. This authored difference does not change the registration count.
