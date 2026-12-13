# Literal paragraph gestures and accessibility

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/paragraph_test.dart:787`, `:827`, and `:1572`. All three original tests passed. The authored Flutter fixture `reference-probes/test/paragraph_span_gestures_test.dart` also passed.

The native mount exposes the original four spoken fragments. Plain text has no activation, tap and double tap are accessibility links with Activate, and long press is a text action with LongPress. Accessibility action requests by ID and by point reach the correct callback without taking keyboard focus. Replacing tap with long press updates the same accessibility node once, cancels a stale live press, and reuses its shaped glyphs without layout. A pointer mask removes the action, not the spoken label, and restoring the mask restores the action.

Actual pointer input is tested separately: only the literal glyph under the press receives tap, hold, or double tap. A pair across two different spans is not a double tap. Gesture spans default to a click cursor, unless explicitly overridden. The authored fixture is not part of the upstream registration count.

Incular's typed recognizer permits only Tap, LongPress, and DoubleTap. Flutter lets an arbitrary recognizer be attached and debug-asserts during assembly for an unsupported type. The unsupported-recognizer test is partial, not paired, because its runtime diagnostic is not replicated.

All six focused Rust test targets passed, including the mounted span, blocked-action, tap-region, rich-fragment, and text-span suites. No full workspace tests were run.
