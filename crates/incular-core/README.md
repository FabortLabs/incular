# incular-core

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Geometry, identity, input, interpolation and lower-level context values. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; shared dependency sources and scoped subscriptions. |

Platform-independent foundation types for Incular. This crate is intentionally
free of windowing and renderer dependencies.

Owns dependency-free geometry, colors, normalized input events, phase dirty
flags, and the generational `Arena`. It does not own tree semantics or layout
policy. Arena IDs are stale after removal, even if the slot is reused.

Hosts with device metadata use `InputEvent::PointerScroll(PointerScrollEvent)`.
A scroll has a logical pointer position and logical delta, plus its device
kind; an optional positive `scale` instead denotes a discrete pinch at that
position. It does not also scroll or generate a pan/zoom gesture. A native
adapter with only a wheel delta can continue to use `InputEvent::ScrollAt`
(or `Scroll` with its last pointer position), treated as mouse input.
Each OS/browser momentum sample is delivered once.

## Opt-in restoration boundary

`RestorationKey`, `RestorationScope`, and `RestorationBackend` form the small
renderer-independent boundary for persisted declarative state. The runtime owns
the scope hierarchy, duplicate-ID checks, snapshot format, diagnostics, and
asynchronous storage. Lower-level crates can read, replace, or remove raw
`serde_json::Value` values through a supplied scope without depending on the
runtime or serializing framework objects. `take_json` removes and returns
the previous value, preserving stored JSON nulls separately from absence.

A key is one stable path segment. Paths remain structured key vectors, so
arbitrary key text is never ambiguously concatenated into a storage path.

### Dependency observer failures

In an unwinding build, `DependencySource::notify` calls remaining live
observers before resuming the first panic. With
`notify_collecting_panics`, callers receive all original payloads in
listener order and decide how to report them.

### Foundation values

`ObserverList` iterates every registration in order. `HashedObserverList`
iterates distinct values in first-registration order while counting
duplicates until each registration has been removed. Both are passive
collections, separate from reactive dependency tracking.

`clamp_double(value, lower, upper)` matches Flutter's inclusive numeric
clamp, including mapping NaN to the upper bound. Use `try_clamp_double`
when the interval might have unordered or NaN bounds.

`CachingIterable` consumes its source lazily and caches values for independent
cursors. Mapping, filtering, expansion, take and skip return derived caches
that share the source. Rust cursors clone values as they yield them.

`time::lerp_duration_micros` interpolates signed duration values in
microseconds and rounds the final result. It does not change the unsigned
`Duration` type used by the runtime clocks.

Use `MergedListenable` to track or subscribe to several dependency sources.
Construction attaches no listener. Dropping an owned `MergedSubscription`
detaches it from every source.

## Recursive tree walks

`recursion::with_recursive_tree_stack` runs one level of a framework tree walk
and moves to a new stack segment first when the current one is nearly used up.
Widget passes and the compositor call it so that no depth of nesting overflows
the stack. A walk too hot to check at every level asks `stack_is_short` every
few levels instead. Traversals that only collect or mark nodes use an explicit
work stack.

## Synchronous diagnostic timing

Create a `DebugTimeline` for a diagnostic scope, enable its collection,
and call `time_sync` around synchronous work. `collect` drains the timed
blocks and provides name-based totals; `reset` discards completed samples.
Instant events may be forwarded separately and do not enter the totals.
