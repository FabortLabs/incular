# Positioned sibling coordinate conversion

Pinned Flutter's unchanged `widgets/coordinates_test.dart:9` passed.
The native mounted Stack places separate globally keyed boxes of
10 × 10 and 20 × 10 at precisely (100, 100) and (100, 200). The
second box converts global (110, 205) back to local (10, 5).
The test goes through the actual public element coordinate conversions,
not just the layout offsets.

The adjacent perspective fixture previously asked an empty SizedBox to
emit a projective paint command. Updating the compositor alone did not
change the failure; with visible content the same scene retains the
projective command as expected. The test now has a real colored child.
The expected geometry and inverse did not change, and no renderer fix
was necessary. All 15 focused coordinate and transform checks passed.
