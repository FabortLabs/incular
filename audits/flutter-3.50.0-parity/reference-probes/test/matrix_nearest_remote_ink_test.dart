import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LongBar extends CustomPainter {
  const _LongBar();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(
      const Rect.fromLTRB(-32768, 4, 7, 12),
      Paint()..color = const Color(0xff508050),
    );
  }

  @override
  bool shouldRepaint(_LongBar oldDelegate) => false;
}

void main() {
  testWidgets('Nearest matrix filtering preserves visible remote ink', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(20, 16);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final key = GlobalKey();
    for (final (xx, xr, y0, y1) in [(5.0, 12, 6, 14), (-3.0, 4, 6, 14)]) {
      final matrix = Float64List.fromList([
        1,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        1,
        0,
        xx,
        2,
        0,
        1,
      ]);
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: ImageFiltered(
            imageFilter: ui.ImageFilter.matrix(
              matrix,
              filterQuality: ui.FilterQuality.none,
            ),
            child: const CustomPaint(painter: _LongBar()),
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
          expect((image.width, image.height), (20 * scale, 16 * scale));
          final bytes = (await tester.runAsync(
            () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          for (var y = 0; y < image.height; y++) {
            for (var x = 0; x < image.width; x++) {
              final covered =
                  x < xr * scale && y >= y0 * scale && y < y1 * scale;
              expect(
                bytes.getUint32(4 * (y * image.width + x)),
                covered ? 0x508050ff : 0,
                reason: '($x,$y) scale $scale shift $xx',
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
