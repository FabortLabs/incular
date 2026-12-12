import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A rotated affine filter samples transparent blue rectangle edges', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    for (final quality in <ui.FilterQuality>[ui.FilterQuality.medium, ui.FilterQuality.low]) {
      final rotation = Matrix4.rotationZ(math.pi / 18);
      await tester.pumpWidget(
        Center(
          child: RepaintBoundary(
            key: key,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: SizedBox.square(
                dimension: 24,
                child: Stack(
                  children: <Widget>[
                    Positioned(
                      left: 8,
                      top: 7,
                      child: ImageFiltered(
                        imageFilter: ui.ImageFilter.matrix(
                          rotation.storage,
                          filterQuality: quality,
                        ),
                        child: const SizedBox(
                          width: 12,
                          height: 8,
                          child: ColoredBox(color: Color(0xFF0000FF)),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await boundary.toImage(pixelRatio: 1);
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        final samples = <(int, int)>[(7, 7), (8, 7), (7, 9), (7, 10), (19, 9), (7, 13), (10, 12)];
        final alpha = <int>[
          for (final (x, y) in samples) bytes.getUint8((y * image.width + x) * 4 + 3),
        ];
        expect(
          alpha,
          quality == ui.FilterQuality.medium
              ? <int>[24, 234, 112, 152, 184, 255, 255]
              : <int>[24, 231, 113, 157, 182, 255, 255],
        );
        image.dispose();
      });
    }
  });
}
