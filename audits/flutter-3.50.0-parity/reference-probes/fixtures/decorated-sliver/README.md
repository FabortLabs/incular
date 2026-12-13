# Pinned DecoratedSliver images

Both 800 × 600 images were generated from the unchanged
`packages/flutter/test/widgets/decorated_sliver_test.dart`, registration
`DecoratedSliver golden test`, using Flutter commit
`ab2912035e160d9cad6306df307576da6128ebdb`. They are local reference
captures, not copies of the separate upstream golden repository.

In a resolved Flutter test package containing the unchanged test:

```sh
flutter test --no-pub --concurrency=1 --update-goldens \
  --plain-name 'DecoratedSliver golden test' test/decorated_sliver_test.dart
flutter test --no-pub --concurrency=1 \
  --plain-name 'DecoratedSliver golden test' test/decorated_sliver_test.dart
```

| File | SHA-256 |
| --- | --- |
| `decorated_sliver.moon.background.png` | `2dd1d41f09343061e631ed9059e8d13927ce19a69bebf120d193516e3bb2eae8` |
| `decorated_sliver.moon.foreground.png` | `a3c86c3e7a557a2a8e1127092334e9c15d62719235a9f93969818c08ebbaa7cc` |
