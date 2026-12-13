# Rendering objects: scheduling and publishing semantics

All five named registrations from the unchanged pinned
`rendering/object_test.dart` passed. Two focused native runtime tests
passed on a mounted tree.

| Original line | Native comparison | Disposition |
| --- | --- | --- |
| 55 | Marking a live render object via its element requests a future frame. Duplicate marks coalesce, the pending semantics flag clears on the frame, layout counts and child paint counts stay unchanged, and no identical native semantics update is sent. | Paired match |
| 77 | An installed runtime callback stays quiet on registration, acquisition and scheduling. Frame flush sends the initial graph and later a changed label on the prior node ID. | Paired match |
| 96 | Explicit publication rejects a missing callback without collecting semantics or requesting a frame. Incular's separate local inspection lease still works. | Paired match of the publication activation contract |
| 101 | Explicit send invokes the installed callback once with the existing semantic graph, without layout, paint or another collection. | Paired match |
| 119 | Removing the mounted semantic subtree retires its render identity and removes its label. Invalidating the old element then produces no work and requests no frame. | Paired match |

The runtime now supports optional semantics publication in addition to
the host's existing pull-based projection. Both consumers remain
independent. The callback receives owned deltas, including real removals
when the final active lease releases a previously published graph.
Three unchanged pinned callback originals and three focused native
publication tests passed. Rust uses the retained Runtime as its entry
point and a typed error rather than Dart's debug assertion. The existing
scheduling/detachment cases remain paired. No layout is required for a
label-only change.

## Scroll geometry published during layout

The existing incremental-versus-full semantics regression caught a
stale cached row after a −2.304 px wheel step: its bounds remained at
y=111.700195 while a full collection reported y=114.00415. The exact
pre-Flow-fix runtime reproduces this, so it was not introduced by the
post-paint pass. When layout applies the sliver translation, the
subsequent compositor tick sees the transform already updated. Layout
now records that movement for semantic geometry at the point where
it commits the layer. All four seeds (1,000 frames), two geometry
controls, the Flow probe, and three publication tests passed. This
does not add an original Flutter registration.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/object_test.dart \
  'ensure frame is scheduled for markNeedsSemanticsUpdate' \
  'onSemanticsUpdate is called during flushSemantics.' \
  'Enabling semantics without configuring onSemanticsUpdate is invalid.' \
  'onSemanticsUpdate during sendSemanticsUpdate.' 'detached RenderObject does not do semantics'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_render_semantics_invalidation -- --test-threads=1
```
