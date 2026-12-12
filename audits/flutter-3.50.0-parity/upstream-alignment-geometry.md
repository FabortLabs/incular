# Alignment arithmetic and resolution

Exact pinned Flutter 3.50.0 `painting/alignment_test.dart` cases:
- :17, :28 cover physical scalar operators, one-line diagnostics, consistent
  equal-value hashes, and interpolation to and from a center-valued null.
- :56, :170, :200, :271 cover zero/one invariants, mixed component
  arithmetic, the exact quarter interpolation, and resolving in either
  direction. The native test replays the original 30-by-30 ordered pairs
  (including null), both directions, both endpoints and all three interior
  times. A tolerance of 0.0002 accounts for Incular's f32 layout values.
- :280 and :309 cover typed arithmetic: physical and directional values
  keep their own coordinate system, and mixed values postpone resolution.
  Signed remainder and truncation controls distinguish Dart's nonnegative
  remainder from Rust's default signed float remainder.
- :322, :338, :343 cover canonical diagnostics, constructors and all 15
  shared constants. Mixed diagnostics print the vertical component once.
  Direct pinned Dart fixed formatting also confirms half-way rounding.
  The factories and constants upgrade the prior partial comparisons.
- :361 and :376 cover rejection of missing text direction. Native fallible
  resolution reports the same diagnostic theme; physical geometry still
  resolves with no ambient direction, while even a zero relative component
  retains the requirement of its original directional type.

The original identity cases :38, :44 and :50 pair through `lerp_ref`.
Two references to the same instance return that exact borrowed endpoint,
while distinct equal values return an owned result. Two absent endpoints
stay absent; nullable, physical/directional and mixed interpolation keep
their existing values and direction resolution. The original :117
directional-coordinate comparison remains credited separately.
The three exact originals and 29 focused configuration tests passed in the
shared geometry identity run.
