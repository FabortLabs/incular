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
| 535, PictureRecorder getter | Reference only. Incular records its display lists directly and does not expose a lazy `PaintingContext.recorder.isRecording` contract. |

No paired credit was added.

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
