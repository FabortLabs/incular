# Rendering object diagnostics, retirement and parent data

The five pinned reference registrations all passed unchanged. The
native comparison ran one mounted retirement test and ten real layout
tests.

| Original line in `rendering/object_test.dart` | Result |
| --- | --- |
| 128, formatted render-object errors | Partial. A real unsupported ListBody constraint produces checked Summary, Info and Hint sections with exact explanatory formatting. Incular does not expose Flutter's custom throwing RenderObject, ErrorDetails stack trace section, or the tested render-object footer. |
| 173, sibling pointers before detach | Partial. Removing a positioned sibling retires its parent data and leaves its live neighbors with identical IDs, child order, and offsets. Reinserting the same key allocates a fresh generation. Native ordered child lists have no externally mutable sibling pointers to clear or assert on. |
| 378, debugDisposed | Partial. The mounted render kind is observable until retirement; the old render ID no longer resolves after retirement, even when a widget with the same key is reinserted. Rust does not retain a disposed object to print its Dart short diagnostic string. |
| 516, wrong parent data type | Partial. The live Stack child exposes its typed placement, while neither an unrelated root nor a retired handle has Stack parent data. Invalid Dart mixin attachment and its assertion text do not exist in this native API. |
| 535, PictureRecorder getter | Paired mismatch. Flutter lazily starts an engine recorder via its getter. Incular starts the same kind of lazy picture via the canvas access and exposes recording state on the context, not a separate engine-recorder handle. |

The initial batch added no paired credit. The recorder follow-up adds one paired mismatch.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/object_test.dart \
  'ensure errors processing render objects are well formatted' \
  'ContainerParentDataMixin requires nulled out pointers to siblings before detach' \
  'RenderObject.dispose sets debugDisposed to true' \
  'ContainerParentDataMixin asserts parentData type' 'PictureRecorder getter'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_parent_data_retirement --test flutter350_list_body_parity \
  -- --test-threads=1
```

## Lazy recorder lifecycle

The exact :535 original and an authored pinned probe passed. In the latter,
requesting the recorder appends exactly one zero-bounds layer; requesting the
canvas reuses it. Finishing publishes an empty Picture, ends the original
recorder, and permits a fresh recording. Finishing again while idle adds
nothing.

The six focused Incular tests passed. The new test starts from an idle
context, requests the canvas twice and observes a single active picture,
then closes and restarts it. The compositor retains two distinct zero-bounds
picture placements but emits no draw commands for either. Incular exposes
a non-starting `PaintingContext::is_recording` query; it does not expose
Flutter's separately owned engine recorder.
