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
