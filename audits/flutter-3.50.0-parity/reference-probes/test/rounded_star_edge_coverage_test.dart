import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('rounded star tip coverage around the physical viewport edge', (
    tester,
  ) async {
    final key = GlobalKey();
    for (final (offset, reference, centerReference) in [
      (0.0, [238, 241, 245, 255, 255, 255], [255, 255, 255, 255]),
      (1.0 / 12.0, [173, 176, 180, 183, 187, 191], [191, 255, 255, 255]),
      (1.0 / 6.0, [109, 112, 116, 119, 123, 127], [127, 255, 255, 255]),
      (2.0 / 3.0, [0, 0, 0, 0, 0, 0], [0, 0, 255, 255]),
    ]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: Transform.translate(
            offset: Offset(0, offset),
            child: const DecoratedBox(
              decoration: ShapeDecoration(
                color: Color(0xff000000),
                shape: StarBorder(pointRounding: 1.0),
              ),
              child: SizedBox.expand(),
            ),
          ),
        ),
      );
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      await tester.runAsync(() async {
        final frame = await render.toImage(pixelRatio: 3);
        try {
          final data = (await frame.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          int alpha(int x, int y) =>
              data.getUint8((y * frame.width + x) * 4 + 3);
          final row = [for (int x = 1194; x < 1206; x++) alpha(x, 0)];
          final center = [for (int y = 0; y < 4; y++) alpha(1200, y)];
          expect(frame.width, 2400);
          expect(frame.height, 1800);
          expect(row, [
            ...reference,
            ...reference.reversed,
          ], reason: 'offset $offset');
          expect(center, centerReference, reason: 'offset $offset');
        } finally {
          frame.dispose();
        }
      });
    }
  });
}
