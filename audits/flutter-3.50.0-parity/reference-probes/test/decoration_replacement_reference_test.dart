import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'replacing a mounted decoration removes its old stroke and rounded corners',
    (tester) async {
      const box = ValueKey<String>('decorated');
      final capture = GlobalKey();
      final original = BoxDecoration(
        color: const Color(0xFF0000FF),
        border: Border.all(color: const Color(0xFFFF0000), width: 4),
        borderRadius: BorderRadius.circular(8),
      );
      const replacement = BoxDecoration(color: Color(0xFF00FF00));
      Widget scene(BoxDecoration decoration) => Center(
        child: RepaintBoundary(
          key: capture,
          child: SizedBox(
            width: 80,
            height: 60,
            child: DecoratedBox(key: box, decoration: decoration),
          ),
        ),
      );
      Future<List<int>?> read(int x, int y) {
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(capture),
        );
        return tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            final bytes = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            final start = (y * image.width + x) * 4;
            return List<int>.generate(
              4,
              (channel) => bytes.getUint8(start + channel),
            );
          } finally {
            image.dispose();
          }
        });
      }

      await tester.pumpWidget(scene(original));
      final render = tester.renderObject(find.byKey(box));
      expect(await read(1, 20), [255, 0, 0, 255]);

      await tester.pumpWidget(scene(replacement));
      expect(tester.renderObject(find.byKey(box)), same(render));
      for (final (x, y) in [(1, 20), (0, 0), (25, 25)]) {
        expect(await read(x, y), [0, 255, 0, 255]);
      }
    },
  );
}
