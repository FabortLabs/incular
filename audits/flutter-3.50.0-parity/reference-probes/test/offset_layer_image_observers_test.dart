import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('image construction notifies only the captured layer subtree', (
    tester,
  ) async {
    const bounds = ui.Rect.fromLTWH(0, 0, 10, 10);
    final root = OffsetLayer();
    final boundary = OffsetLayer(offset: const ui.Offset(50, 70));
    final sibling = OffsetLayer();
    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder)
        .drawRect(bounds, ui.Paint()..color = const ui.Color(0xff123456));
    final picture = PictureLayer(bounds)..picture = recorder.endRecording();
    boundary.append(picture);
    root
      ..append(boundary)
      ..append(sibling);

    final seen = <String>[];
    final unsubscribe = <VoidCallback>[
      root.addCompositionCallback((_) => seen.add('window')),
      boundary.addCompositionCallback((_) => seen.add('capture')),
      picture.addCompositionCallback((_) => seen.add('picture')),
      sibling.addCompositionCallback((_) => seen.add('sibling')),
    ];
    addTearDown(() {
      for (final remove in unsubscribe) {
        remove();
      }
      root.dispose();
    });

    root.buildScene(ui.SceneBuilder()).dispose();
    expect(seen, ['window', 'capture', 'picture', 'sibling']);
    for (var call = 0; call < 2; call++) {
      seen.clear();
      final image = boundary.toImageSync(bounds);
      expect(seen, ['capture', 'picture']);
      expect((image.width, image.height), (10, 10));
      image.dispose();
    }

    seen.clear();
    await tester.runAsync(() async {
      final pending = boundary.toImage(bounds);
      expect(seen, ['capture', 'picture']);
      final image = await pending;
      expect((image.width, image.height), (10, 10));
      expect(seen, ['capture', 'picture']);
      image.dispose();
    });
    seen.clear();
    root.buildScene(ui.SceneBuilder()).dispose();
    expect(seen, ['window', 'capture', 'picture', 'sibling']);
  });
}
