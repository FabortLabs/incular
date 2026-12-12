// Authored probe: equal painted glyph sizes need not use equal thresholds.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/src/widgets/_accessibility_evaluations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'contrast uses the unscaled style size for identical raster clips',
    (tester) async {
      final semantics = tester.ensureSemantics();
      const capture = ValueKey<String>('capture');
      const evaluation = MinimumTextContrastEvaluation(
        minNormalTextContrastRatio: 4.5,
        minLargeTextContrastRatio: 3,
      );

      Future<Uint8List> sample(double fontSize, double scale) async {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: RepaintBoundary(
                key: capture,
                child: SizedBox.square(
                  dimension: 100,
                  child: ColoredBox(
                    color: const Color(0xFFFFFFFF),
                    child: Center(
                      child: Text(
                        'x',
                        textScaler: TextScaler.linear(scale),
                        style: TextStyle(
                          fontFamily: 'Ahem',
                          fontSize: fontSize,
                          fontWeight: FontWeight.normal,
                          color: const Color(0xFF888888),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final result = (await tester.runAsync(
          () => evaluation.evaluate(tester.binding),
        ))!;
        if (fontSize == 14) {
          expect(result.violations, hasLength(1));
          expect(
            result.violations.single.reason,
            contains('at least 4.5 but found 3.54'),
          );
        } else {
          expect(result.violations, isEmpty);
        }

        return (await tester.runAsync(() async {
          final render = tester.renderObject<RenderRepaintBoundary>(
            find.byKey(capture),
          );
          final image = await render.toImage();
          try {
            final bytes = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            return bytes.buffer.asUint8List(
              bytes.offsetInBytes,
              bytes.lengthInBytes,
            );
          } finally {
            image.dispose();
          }
        }))!;
      }

      final smaller = await sample(14, 2);
      final larger = await sample(28, 1);
      expect(smaller, orderedEquals(larger));
      final rgbs = <int>{};
      final bytes = ByteData.sublistView(smaller);
      for (var offset = 0; offset < smaller.length; offset += 4) {
        rgbs.add(bytes.getUint32(offset));
      }
      expect(rgbs, containsAll(<int>[0x888888FF, 0xFFFFFFFF]));
      semantics.dispose();
    },
  );
}
