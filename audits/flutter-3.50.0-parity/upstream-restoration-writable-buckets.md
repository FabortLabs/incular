# Writable Flutter restoration buckets

The opt-in binary restoration session now supports owned writable bucket
handles. It does not change the native JSON persistence or its owner leases.

Five pinned Flutter cases in `services/restoration_bucket_test.dart` and
14 focused Rust checks (seven writable and seven root-channel) passed.
The paired cases compare actual raw bucket data, not API names:

- :13: Root writes and removals, explicit null versus missing entries,
  owner identity, and dirty scheduling across repeated writes.
- :147: Claiming saved data retains the child's values and records the
  caller's owner without scheduling a write.
- :172: A new claim is empty, marks the tree dirty, and survives a
  binary save under its restoration ID even before a value is written.
- :305: Removing the last value or child removes its entire raw map.

:65 remains partial. The Rust control compares child values and null
handling through a real child claim; the original constructs a directly
attached unclaimed bucket, a separate setup path that
the writable session does not yet expose. A supplemental check confirms
that a staged duplicate cannot overwrite the incumbent before release
and that a failed save leaves the session dirty. An over-depth test
confirms a native codec error does not acknowledge a write.

The standalone session can be seeded from an engine snapshot.
The optional [channel](upstream-restoration-root-channel.md) owns its
root generations, and the [runtime binding](upstream-restoration-frame-boundary.md)
also produces outbound engine `put` calls.

## Authored value-equality comparison

A supplemental pinned Flutter VM probe exercises the actual outbound
`put` call. Equal int/double writes do not change the saved value's
type or schedule another save. The VM compares the integer as a double
even at an adjacent-integer rounding boundary above 2^53. Signed zero
is retained when overwritten with an equal zero; repeated NaN writes
do schedule saves. Dart suppresses writes of the same list object,
but saves distinct lists, maps and typed buffers even when their
contents agree. Incular's wire values are owned; writing a newly
constructed or cloned compound value corresponds to writing a distinct
object, not aliasing a live Dart collection. The 20 focused Rust
bucket checks and ten channel checks passed. This authored probe does
not increment the upstream registration count.

## The two registrations left open by the JSON store

:65 and :200 were first compared with the native JSON store, which keeps
owner labels instead of owners and writes its own document. The writable
buckets above are Incular's counterpart of the class under test, and they
settle both:

- :65: `child_values_write_remove_and_retain_exactly_their_own_raw_data`
  runs the original's sequence on a saved child: its ID, the same owner
  object, the saved value, an overwrite, an added value, two removals and an
  explicit null, with the raw `c`/`child1`/`v` map checked after each save.
  Claiming a saved child schedules nothing, like `RestorationBucket.child`,
  so the separate constructor needs no counterpart.
- :200: `a_competing_claim_is_private_until_the_incumbent_disposes` claims
  `child1` twice. The second claim starts empty. While the first is still
  held, a save returns `DuplicateClaim` with the parent and the child, where
  Flutter throws, and the first owner keeps its value. Only the delivery of
  the [error](upstream-error-shape.md) differs.
