# Widget debug diagnostics

## Compositing-layer creators

The original `widgets/debug_test.dart:273` passed on pinned Flutter.
The mounted native fixture identifies the actual retained opacity, color
filter, image blur, backdrop filter, shader mask, and unlinked follower
layers and resolves each creator to the widget that mounted it in its
own tree. Updating opacity retains the layer and its creator. A raw
image that gains a tint attaches creator metadata to its new layer;
turning tint off retires that metadata and it doesn't alias a later
layer. Standalone manual layers have no widget creator. No change is
made to release scenes or painter output. Both focused native tests
passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/debug_test.dart \
  'debugCreator of layers should not be null'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_layer_debug_creator -- --test-threads=1
```

## Duplicate widget keys

The two original duplicate-key cases (`widgets/debug_test.dart:12,38`)
and the authored Flutter probe passed. Incular's checked debug helpers
and mounted sibling validation share the same first-duplicate detector.
Native tests verify the default parent description and key in the mount
error, a caller-provided prefix, first-repeat order beyond the inline key
buffer, and that the same key under two different parents is legal.
Diagnostic substance and line breaks are checked; adaptive wrapping is
not separately tested. The focused duplicate and global key run passed
all 17 tests.
