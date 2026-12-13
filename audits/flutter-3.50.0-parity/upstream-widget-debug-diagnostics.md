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

## Builder return values

The original `widgets/debug_test.dart:144` passed on the pinned reference.
The native checked helper tests both absent and identity-equal results,
including the exact wrapped text, diagnostic levels, and typed offending
widget node. A different descriptor with the same configuration is legal.
An ordinary Rust builder cannot return a null widget; the helper accepts an
optional value so callers can validate that input explicitly.

The actual mounted builder rejects its own descriptor, directly and below
declarative child edges, before mounting any of the invalid subtree. This
also prevents the direct failure in release builds. The runtime fixture
checks that the existing root is intact, then successfully updates and lays
out distinct nested builders. The public Container diagnostic name survives
its lowering without adding a render node. All 37 selected native builder,
layout-builder, container, and global-key tests passed.

### A recursive result does not abort the frame

The unchanged pinned `widgets/build_fail_test.dart:9` reports a typed
`FlutterError` when a Builder returns its own widget. Two authored Flutter
controls verify ordinary Builder and LayoutBuilder mount an ErrorWidget,
leave a healthy sibling mounted, report once while unchanged, and recover
when the owner next returns a valid child.

The native frame previously returned a layout error instead of drawing.
The cycle check still rejects the invalid descriptor before mounting
anything from it. Now it delivers the structured error to the regular
scoped handler and installs just the fallback. The native fixtures check
actual fallback paint, preserved parent identity and recovery for both
builder types, with an extra nested-cycle control. A constraint-dependent
builder inside a preview still uses the preview layout error boundary.
Other layout and reconciliation errors are unaffected. All 24 focused
native checks passed.

## Table and MediaQuery scope checks

Both pinned originals (`widgets/debug_test.dart:58,89`) and three
authored Flutter controls passed. Mounted Incular contexts reproduce the
summary, description, typed offending element, quoted ownership chain
and, for MediaQuery, the hint. The native root fixture matches Flutter's
ownership-chain wrapping. A Table matches itself and an actual ancestor
across a lookup-only boundary. A MediaQuery matches itself and exposes
a scope to descendants, without subscribing the debug reader to data
changes. Bare runtime viewport metrics do not create an inherited
MediaQuery. Both new native checks and the adjacent Table and MediaQuery
targets passed.

## WidgetsLocalizations scope

The pinned original `widgets/debug_test.dart:222` and a separate
scope/resource probe passed. A mounted context outside WidgetsApp
does not implicitly receive widget resources. Inside an app the
checked helper finds the actual typed resource, and the default
direction, copy label, reorder announcements, and radio hint
match the pinned neutral widgets library. An explicit French
resource scope can replace one label without losing the defaults.
A bare Incular application catalog is still not itself a widget
resource scope. The error includes the offending mounted element,
the missing-resource explanation, and an introduction hint.
All 15 selected native WidgetsApp, RawRadio, and localization
checks passed.
