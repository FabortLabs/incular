import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LongBar extends CustomPainter {
  const _LongBar(this.right);

  final double right;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(
      Rect.fromLTRB(-32768, 4, right, 12),
      Paint()..color = const Color(0xff508050),
    );
  }

  @override
  bool shouldRepaint(_LongBar oldDelegate) => oldDelegate.right != right;
}

void main() {
  testWidgets('Morphology keeps only reachable remote ink', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(20, 16);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final key = GlobalKey();
    for (final (right, dilate, xEnd, yStart, yEnd) in [
      (7.0, true, 9, 2, 14),
      (7.0, false, 5, 6, 10),
      (-3.0, true, 0, 0, 0),
    ]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: ImageFiltered(
            imageFilter: dilate
                ? ui.ImageFilter.dilate(radiusX: 2, radiusY: 2)
                : ui.ImageFilter.erode(radiusX: 2, radiusY: 2),
            child: CustomPaint(painter: _LongBar(right)),
          ),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      for (final scale in [1, 2]) {
        final image = (await tester.runAsync(
          () => boundary.toImage(pixelRatio: scale.toDouble()),
        ))!;
        try {
          final pixels = (await tester.runAsync(
            () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          expect((image.width, image.height), (20 * scale, 16 * scale));
          for (var y = 0; y < image.height; y++) {
            for (var x = 0; x < image.width; x++) {
              final covered =
                  x < xEnd * scale && y >= yStart * scale && y < yEnd * scale;
              expect(
                pixels.getUint32((y * image.width + x) * 4),
                covered ? 0x508050ff : 0,
                reason: 'right=$right dilate=$dilate scale=$scale ($x,$y)',
              );
            }
          }
        } finally {
          image.dispose();
        }
      }
    }
  });
}
