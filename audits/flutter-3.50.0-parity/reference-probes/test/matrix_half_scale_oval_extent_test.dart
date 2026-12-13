import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Ink extends CustomPainter {
  const _Ink(this.radius, this.rounded);

  final double radius;
  final bool rounded;

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(8, 14 - radius);
    final color = Paint()..color = const Color(0xff0000ff);
    if (rounded) {
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          Rect.fromCircle(center: center, radius: radius),
          Radius.circular(radius),
        ),
        color,
      );
    } else {
      canvas.drawCircle(center, radius, color);
    }
    canvas.drawRect(
      const Rect.fromLTRB(18, -3, 20, 8),
      Paint()..color = const Color(0xffff0000),
    );
  }

  @override
  bool shouldRepaint(_Ink old) =>
      old.radius != radius || old.rounded != rounded;
}

void main() {
  testWidgets('Half scale keeps text beyond the painted shape', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(80, 60);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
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
    await tester.pumpWidget(
      RepaintBoundary(
        key: key,
        child: ImageFiltered(
          imageFilter: ui.ImageFilter.matrix(matrix),
          child: const Directionality(
            textDirection: TextDirection.ltr,
            child: Stack(
              children: [
                Positioned(
                  left: 0,
                  top: 0,
                  width: 40,
                  height: 12,
                  child: ColoredBox(color: Color(0xff0000ff)),
                ),
                Positioned(
                  left: 0,
                  top: 40,
                  child: Text(
                    'ink',
                    style: TextStyle(fontSize: 16, color: Color(0xffffffff)),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    final render =
        key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final image = (await tester.runAsync(render.toImage))!;
    try {
      final bytes = (await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      final lower = bytes.buffer.asUint8List(bytes.offsetInBytes + 18 * 80 * 4);
      expect(
        Iterable<int>.generate(lower.length ~/ 4)
            .any((i) => lower[i * 4] > 0 && lower[i * 4 + 3] > 0),
        isTrue,
      );
    } finally {
      image.dispose();
    }
  });

  testWidgets('The occupied oval extent sets the half-scale mip grid', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(20, 16);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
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
    for (final (radius, redEdge, redBody) in [
      (2.0, [0, 0, 0, 0, 0], [255, 255, 255, 233, 26]),
      (3.0, [10, 10, 10, 8, 2], [223, 223, 223, 206, 20]),
      (4.0, [0, 0, 0, 0, 0], [255, 255, 255, 233, 26]),
    ]) {
      for (final rounded in [false, true]) {
        await tester.pumpWidget(
          RepaintBoundary(
            key: key,
            child: ImageFiltered(
              imageFilter: ui.ImageFilter.matrix(matrix),
              child: CustomPaint(painter: _Ink(radius, rounded)),
            ),
          ),
        );
        final render =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = (await tester.runAsync(render.toImage))!;
        try {
          final bytes = (await tester.runAsync(
            () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
          ))!;
          int pixel(int x, int y) => bytes.getUint32(4 * (y * 20 + x));
          for (var y = 7; y < 16; y++) {
            for (var x = 0; x < 20; x++) {
              expect(
                pixel(x, y),
                0,
                reason: 'tail for $radius/$rounded at ($x,$y)',
              );
            }
          }
          expect(pixel(4, 6) & 0xffffff00, 0xff00);
          expect(pixel(4, 6) & 255, greaterThanOrEqualTo(198));
          for (var y = 0; y < 7; y++) {
            for (var x = 7; x < 20; x++) {
              final alpha = switch (x) {
                8 when y < 5 => redEdge[y],
                9 when y < 5 => redBody[y],
                _ => 0,
              };
              expect(
                pixel(x, y),
                alpha == 0 ? 0 : 0xff000000 | alpha,
                reason: 'sibling for $radius/$rounded at ($x,$y)',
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
