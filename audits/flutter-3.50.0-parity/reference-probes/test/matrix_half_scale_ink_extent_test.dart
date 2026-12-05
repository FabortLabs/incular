import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Ink extends CustomPainter {
  const _Ink(this.overflow);

  final bool overflow;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(
      const Rect.fromLTWH(4, 10, 8, 4),
      Paint()..color = const Color(0xff0000ff),
    );
    canvas.drawRect(
      Rect.fromLTRB(18, -3, overflow ? 24 : 20, 8),
      Paint()..color = const Color(0xffff0000),
    );
  }

  @override
  bool shouldRepaint(_Ink oldDelegate) => oldDelegate.overflow != overflow;
}

void main() {
  testWidgets('Half-scale matrix preserves the painted extent', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(20, 16);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final key = GlobalKey();
    final matrix = Float64List.fromList([
      0.5,
      0,
      0,
      0,
      0,
      0.5,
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
    ]);
    for (final overflow in [false, true]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: ImageFiltered(
            imageFilter: ui.ImageFilter.matrix(matrix),
            child: CustomPaint(painter: _Ink(overflow)),
          ),
        ),
      );
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = (await tester.runAsync(boundary.toImage))!;
      try {
        final bytes = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        final redEnd = overflow ? 12 : 10;
        for (var y = 0; y < 16; y++) {
          for (var x = 0; x < 20; x++) {
            final expected = switch ((x, y)) {
              (>= 9, <= 4) when x < redEnd =>
                0xff000000 | [255, 255, 255, 233, 26][y],
              (>= 2 && <= 5, >= 4 && <= 6) => 0xff00 | [16, 226, 255][y - 4],
              _ => 0,
            };
            expect(
              bytes.getUint32(4 * (y * 20 + x)),
              expected,
              reason: 'overflow ${overflow}, pixel ($x,$y)',
            );
          }
        }
      } finally {
        image.dispose();
      }
    }
  });
}
