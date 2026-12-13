# PhysicalModel and PhysicalShape reference captures

These thirteen 400 × 400 images were generated from the unchanged
`packages/flutter/test/widgets/shadow_test.dart` at pinned Flutter
`ab2912035e160d9cad6306df307576da6128ebdb`, then verified without
updating them. They are local captures, not copies of the separately
hosted upstream baseline.

```sh
flutter test --no-pub --concurrency=1 --update-goldens \
  --plain-name 'Shadows with Physical' test/shadow_test.dart
flutter test --no-pub --concurrency=1 \
  --plain-name 'Shadows with Physical' test/shadow_test.dart
```

The two model images cover a single elevation before and after the debug
switch. The eleven path images cover every expansion of the original
dynamic registration.
