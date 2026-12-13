import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Ink extends CustomPainter {
  const _Ink(this.overflow, {this.shift = 0, this.clipped = false});

  final bool overflow;
  final double shift;
  final bool clipped;

  @override
  void paint(Canvas canvas, Size size) {
    const blue = Rect.fromLTWH(4, 10, 8, 4);
    if (clipped) {
      canvas.save();
      canvas.clipRect(blue, doAntiAlias: false);
      canvas.save();
      canvas.clipRect(const Rect.fromLTWH(14, 17, 12, 6), doAntiAlias: false);
      canvas.drawRect(
        const Rect.fromLTWH(0, 6, 30, 18),
        Paint()..color = const Color(0xff000000),
      );
      canvas.restore();
    }
    canvas.drawRect(
      clipped ? const Rect.fromLTWH(0, 6, 16, 12) : blue,
      Paint()..color = const Color(0xff0000ff),
    );
    if (clipped) {
      canvas.restore();
      canvas.save();
      canvas.clipRect(
        Rect.fromLTRB(14, -4, overflow ? 24 : 20, 9),
        doAntiAlias: false,
      );
      canvas.save();
      canvas.clipRect(const Rect.fromLTWH(18, -3, 12, 11), doAntiAlias: false);
    }
    canvas.drawRect(
      clipped
          ? const Rect.fromLTWH(17, -9, 15, 22)
          : Rect.fromLTRB(
              18 + shift,
              -3 + shift,
              (overflow ? 24 : 20) + shift,
              8 + shift,
            ),
      Paint()..color = const Color(0xffff0000),
    );
    if (clipped) {
      canvas.restore();
      canvas.restore();
    }
  }

  @override
  bool shouldRepaint(_Ink oldDelegate) =>
      oldDelegate.overflow != overflow ||
      oldDelegate.shift != shift ||
      oldDelegate.clipped != clipped;
}

void configureView(WidgetTester tester) {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(20, 16);
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
}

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

void main() {
  testWidgets('Half-scale matrix preserves the painted extent', (tester) async {
    configureView(tester);
    final key = GlobalKey();
    for (final overflow in [false, true]) {
      for (final clipped in [false, true]) {
        await tester.pumpWidget(
          RepaintBoundary(
            key: key,
            child: ImageFiltered(
              imageFilter: ui.ImageFilter.matrix(matrix),
              child: CustomPaint(painter: _Ink(overflow, clipped: clipped)),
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
                reason: 'overflow $overflow, clipped $clipped, pixel ($x,$y)',
              );
            }
          }
        } finally {
          image.dispose();
        }
      }
    }
  });

  testWidgets('Half-scale mip rounds fractional byte samples up', (
    tester,
  ) async {
    configureView(tester);
    final key = GlobalKey();
    for (final (shift, red) in [
      (
        -0.75,
        [
          [96, 159, 0],
          [96, 159, 0],
          [93, 155, 0],
          [61, 100, 0],
          [3, 4, 0],
        ],
      ),
      (
        -0.5,
        [
          [64, 191, 0],
          [64, 191, 0],
          [63, 188, 0],
          [46, 139, 0],
          [3, 10, 0],
        ],
      ),
      (
        -0.25,
        [
          [32, 223, 0],
          [32, 223, 0],
          [32, 221, 0],
          [26, 183, 0],
          [3, 18, 0],
        ],
      ),
      (
        0.25,
        [
          [15, 176, 64],
          [15, 176, 64],
          [15, 176, 64],
          [13, 166, 57],
          [5, 34, 17],
        ],
      ),
      (
        0.5,
        [
          [10, 156, 80],
          [10, 156, 80],
          [10, 156, 80],
          [9, 149, 74],
          [4, 49, 28],
        ],
      ),
      (
        0.75,
        [
          [5, 137, 96],
          [5, 137, 96],
          [5, 137, 96],
          [5, 132, 92],
          [3, 60, 43],
        ],
      ),
    ]) {
      await tester.pumpWidget(
        RepaintBoundary(
          key: key,
          child: ImageFiltered(
            imageFilter: ui.ImageFilter.matrix(matrix),
            child: CustomPaint(painter: _Ink(false, shift: shift)),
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
        for (var y = 0; y < 16; y++) {
          for (var x = 0; x < 20; x++) {
            final expected = switch ((x, y)) {
              (>= 8 && <= 10, <= 4) when red[y][x - 8] != 0 =>
                0xff000000 | red[y][x - 8],
              (>= 2 && <= 5, >= 4 && <= 6) when shift < 0 || x <= 4 =>
                0xff00 | [16, 226, 255][y - 4],
              (5, >= 4 && <= 6) => 0xff00 | [13, 207, 230][y - 4],
              (6, >= 4 && <= 6) when shift > 0 => 0xff00 | [3, 20, 25][y - 4],
              _ => 0,
            };
            expect(
              bytes.getUint32(4 * (y * 20 + x)),
              expected,
              reason: 'shift $shift, pixel ($x,$y)',
            );
          }
        }
      } finally {
        image.dispose();
      }
    }
  });
}
