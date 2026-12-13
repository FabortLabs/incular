# Raw scrollbar wheel and thumb drag interaction

Flutter 3.50.0 `widgets/scrollbar_test.dart:1454,2840` passed in the pinned
Linux runner, including all six `TargetPlatform` variants for :2840.
`crates/incular-runtime/tests/flutter350_raw_scrollbar_input.rs` verifies
that the same 4000×4000 scene moves the thumb exactly 10 px. With the
thumb still held, a +20 wheel sample over the visible track leaves the
native position and paint unchanged. A -90 wheel sample over the
viewport moves normally, and lifting the touch does not restore the
old position. The change applies only to the native held track; the
pinned fixture's web branch was not executed on Linux.

Without a held thumb, a +30 wheel sample over x=798 and +70 over
x=198 reach offsets 30 and 100, with matching thumb geometry on all
six native platform policies. Tests also cover cursor routing and
wheel-axis modifiers. Neither the default track nor its border
paints unsolicited visible ink.
