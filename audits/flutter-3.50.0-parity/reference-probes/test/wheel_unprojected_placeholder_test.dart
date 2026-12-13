// Isolate a wheel row's shallow compound stroke from the cylindrical camera.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A wheel-height Placeholder before and after flat magnification',
    (WidgetTester tester) async {
      final output = Platform.environment['INCULAR_WHEEL_FLAT_DIR'];
      expect(output, isNotNull);
      for (final scale in [1.0, 2.0]) {
        final key = GlobalKey();
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 800,
                height: 110,
                child: RepaintBoundary(
                  key: key,
                  child: Stack(
                    children: [
                      Positioned(
                        top: 30,
                        left: 0,
                        width: 800,
                        height: 50,
                        child: Transform.scale(
                          scale: scale,
                          child: const Placeholder(),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.runAsync(() async {
          final boundary =
              key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
          final image = await boundary.toImage();
          try {
            expect((image.width, image.height), (800, 110));
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            final pixels = data.buffer.asUint8List(
              data.offsetInBytes,
              data.lengthInBytes,
            );
            expect(pixels[3], 0);
            expect(pixels[(800 * 55 + 400) * 4 + 3], 255);
            final samples = scale == 1
                ? [(57, 32, 104), (150, 38, 152), (200, 68, 120)]
                : [(150, 37, 151), (200, 69, 119), (341, 53, 88)];
            for (final (x, y, alpha) in samples) {
              expect(
                pixels[(y * 800 + x) * 4 + 3],
                alpha,
                reason: 'at ($x, $y)',
              );
            }
            File('$output/flutter_flat_${scale.toInt()}.rgba')
                .writeAsBytesSync(pixels);
          } finally {
            image.dispose();
          }
        });
      }
    },
  );
}
