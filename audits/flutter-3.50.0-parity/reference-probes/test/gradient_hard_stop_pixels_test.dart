// Pixel-centre samples before, on and after clamped/repeated hard stops.
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const black = Color(0xBF000000);
const yellow = Color(0xBFFFFF00);
const cyan = Color(0xBF00FFFF);
const magenta = Color(0xBFFF00FF);

class _HardStops extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final abrupt = Paint()
      ..shader = ui.Gradient.linear(
        const Offset(.5, 0),
        const Offset(12.5, 0),
        const [black, yellow, yellow, black],
        const [.25, .25, .75, .75],
        TileMode.repeated,
      );
    canvas.drawRect(const Rect.fromLTWH(0, 0, 26, 8), abrupt);
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        const Rect.fromLTWH(0, 8, 26, 8),
        const Radius.circular(2),
      ),
      abrupt,
    );
    canvas.drawPath(Path()..addRect(const Rect.fromLTWH(0, 16, 26, 8)), abrupt);

    // Three colours in a range of 0.0005, far closer than two 256-LUT taps.
    final clustered = Paint()
      ..shader = ui.Gradient.linear(
        const Offset(-1999.5, 0),
        const Offset(2000.5, 0),
        const [black, black, cyan, cyan, magenta, magenta],
        const [0, .5, .5, .5005, .5005, 1],
      );
    canvas.drawRect(const Rect.fromLTWH(0, 24, 26, 8), clustered);
    for (final (top, start, end, colors, positions) in [
      (32.0, 3.5, 15.5, const [black, yellow, yellow], const [0.0, 0.0, 1.0]),
      (40.0, 3.5, 15.5, const [black, black, yellow], const [0.0, 1.0, 1.0]),
      (48.0, .5, 12.5, const [black, yellow, yellow], const [.25, .25, .75]),
    ]) {
      canvas.drawRect(
        Rect.fromLTWH(0, top, 26, 8),
        Paint()
          ..shader = ui.Gradient.linear(
            Offset(start, 0),
            Offset(end, 0),
            colors,
            positions,
          ),
      );
    }
  }

  @override
  bool shouldRepaint(_HardStops oldDelegate) => false;
}

void main() {
  testWidgets('Hard stops choose a side without a blended extra color', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    await tester.pumpWidget(
      Center(
        child: RepaintBoundary(
          key: key,
          child: CustomPaint(size: const Size(26, 56), painter: _HardStops()),
        ),
      ),
    );
    final boundary =
        key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final samples = await tester.runAsync(() async {
      final image = await boundary.toImage();
      try {
        final bytes = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        return [
          for (final (x, y) in [
            for (final y in [4, 12, 20])
              for (final x in [2, 3, 4, 8, 9, 10, 14, 15, 16, 20, 21, 22])
                (x, y),
            for (final x in [0, 1, 2, 3]) (x, 28),
            for (final x in [2, 3, 4]) (x, 36),
            for (final x in [14, 15, 16]) (x, 44),
            for (final x in [2, 3, 4]) (x, 52),
          ])
            [
              for (var i = 0; i < 4; i++)
                bytes.getUint8((y * image.width + x) * 4 + i),
            ],
        ];
      } finally {
        image.dispose();
      }
    });
    const b = [0, 0, 0, 191], y = [255, 255, 0, 191];
    const step = [b, y, y, y, b, b, b, y, y, y, b, b];
    expect(samples, [
      ...step,
      ...step,
      ...step,
      [0, 255, 255, 191],
      [0, 255, 255, 191],
      [255, 0, 255, 191],
      [255, 0, 255, 191],
      b,
      y,
      y,
      b,
      y,
      y,
      b,
      y,
      y,
    ]);
  });
}
