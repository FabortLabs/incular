# BoxDecoration shadow reference captures

Both 200 × 200 RGBA images were generated with the unchanged
`packages/flutter/test/widgets/shadow_test.dart` from pinned Flutter
`ab2912035e160d9cad6306df307576da6128ebdb`, using:

```sh
flutter test --no-pub --concurrency=1 --update-goldens \
  --plain-name 'Shadows on BoxDecoration' test/shadow_test.dart
flutter test --no-pub --concurrency=1 \
  --plain-name 'Shadows on BoxDecoration' test/shadow_test.dart
```

The second invocation passed without changing the images. These are
local pinned captures, not files copied from the remote golden repository.

| File | SHA-256 |
| --- | --- |
| `shadow.BoxDecoration.disabled.png` | `217cf21456e7da3b7493cc545220c3d840e97c996a072385cbc5444adbc319b7` |
| `shadow.BoxDecoration.enabled.png` | `19e000702afa39b4c56861d159779891590449e0fc2be4a70cd08487ad2a8ec8` |
