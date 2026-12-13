// The diagnostic shader is anchored in its active Flutter paint canvas,
// not in the painted stripe rectangle or the entire viewport.
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Overflow stripes follow the nearest paint canvas', (
    WidgetTester tester,
  ) async {
    const black = <int>[0, 0, 0, 191];
    const yellow = <int>[255, 255, 0, 191];
    final capture = GlobalKey();
    final rowKey = GlobalKey();
    for (final (isolated, translated) in [
      (false, false),
      (true, false),
      (false, true),
      (true, true),
    ]) {
      for (final left in [10, 18, 10]) {
        final row = Row(
          key: rowKey,
          children: const [SizedBox(width: 120, height: 10)],
        );
        Widget content = isolated ? RepaintBoundary(child: row) : row;
        if (translated) {
          content = Transform.translate(
            offset: Offset(left - 10.0, 0),
            child: content,
          );
        }
        await tester.pumpWidget(
          RepaintBoundary(
            key: capture,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Stack(
                children: [
                  Positioned(
                    left: translated ? 10 : left.toDouble(),
                    top: 10,
                    width: 100,
                    height: 300,
                    child: content,
                  ),
                ],
              ),
            ),
          ),
        );
        final exception = tester.takeException();
        if (exception != null) {
          expect(exception, isFlutterError);
          expect(exception.toString(), contains('overflowed by 20 pixels'));
        }
        final boundary =
            capture.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final rgba = await tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            final pixel = (18 * image.width + left + 90) * 4;
            return [for (var i = 0; i < 4; i++) data.getUint8(pixel + i)];
          } finally {
            image.dispose();
          }
        });
        expect(rgba, !isolated && left == 18 ? yellow : black);
      }
    }
  });
}
