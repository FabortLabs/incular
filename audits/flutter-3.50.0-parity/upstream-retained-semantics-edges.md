# Retained accessibility on zero surfaces and rich-text changes

Both unchanged pinned Flutter registrations passed.

## Zero-area surface keeps the window root

`semantics_zero_surface_size_test.dart:11` initially has a 2400 × 1800
window root at device pixel ratio 3 and one selected semantic child.
After a zero-size resize the root keeps ID 0 and has zero bounds with no
children. Incular previously skipped the zero-size frame and kept
publishing the old, still-actionable projection.

The application now withdraws the published children without laying out
or drawing a zero-size surface. The desktop resize path publishes this
change even if no redraw is delivered. The mounted test applies the
actual AccessKit update to its tree consumer, verifies the retained
root ID and bounds, verifies its selected child disappeared, and checks
that repeated zero-size sync sends nothing. The mobile projection
likewise removes its published node while the underlying semantic
identity survives and is restored when the surface grows. New actions
are gated while the surface is zero.

## Rich text preserves only the live span identities

`text_semantics_test.dart:13` associates the native projected paragraph
with ID 1 and its three tappable labels with IDs 2, 3 and 4. Explicitly
marking semantics dirty and repainting retains those IDs and publishes
no duplicate native update. After changing recognizers and removing
the last span, its native ID disappears while the others are retained.
Adding it back creates a new ID without changing the survivors. The Rust
test checks both retained identities and their actual AccessKit mappings.

The seven focused forest and rich-text checks passed. The desktop host
also compiled with its native accessibility feature path; the test does
not require an interactive desktop screen reader.
