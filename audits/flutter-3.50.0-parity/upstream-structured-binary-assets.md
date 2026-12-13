# Structured binary asset caching

Six pinned `services/asset_bundle_test.dart` controls pair:
:82, :116, :147, :189, :210 and :277. The :116 and :147 rows
replace their earlier partial comparisons.

Binary structured loads hand the byte slice to the parser
without a UTF-8 round trip. The test decodes the actual
StandardMessageCodec bytes for the Flutter manifest
`{"one":[]}` using Incular's platform codec. A warm binary
read returns the existing value synchronously and never
calls a replacement parser. Parser failures report the
source asset and can be retried.

Cached text, parsed text and parsed binary are independent,
even for the same key. A complete clear removes all three;
targeted eviction invalidates only the selected key. The
binary path also obeys the in-flight generation guard added
for memory pressure, so old results cannot refill a cleared
cache. The erased asset trait has a binary parser helper as
well; like the older erased text helper it does not cache
typed parse results. The concrete caching bundle supplies the
typed cache for Rust consumers that want it.

Sixteen focused native checks passed across binary assets,
controlled invalidation, root pressure and packaged notices.

```sh
cargo test --locked -j 1 -p incular-runtime --test flutter350_structured_binary_assets --test flutter350_root_asset_pressure -p incular-assets --test flutter350_asset_cache_generation --test flutter350_license_notices -- --test-threads=1
```

## Overlapping structured reads share the pending parse

The pinned authored probe starts a text or binary parse, holds it open,
and requests the same key again. The second Flutter call returns the
same pending future, the parser runs once, and both callers get the
same object. Named eviction causes one new fetch and parse.

The native baseline had a different race: an erased root reader could
start a second parser while the concrete bundle was parsing the same
text key. Both synchronous entry points now share a reservation in
that key's text or binary namespace. Waiting readers get the same
value or failure without another fetch. Parser code runs without
holding the cache mutex; a cycle across two parsers produces an
error rather than a deadlock.

Named eviction and clear retire the reservation. A new read can
complete before the old reader is released, and the old result still
reaches callers already waiting for it without replacing the new cache
entry. A panicking parser also retires its reservation so a later read
can recover. The existing uncached APIs and independent callback
manifest path keep their prior behavior. This is an authored native
thread-concurrency comparison, not another upstream registration.

All 34 focused native asset and runtime checks passed, including new
overlap, cyclic dependency, panic recovery, and late-completion cases.
