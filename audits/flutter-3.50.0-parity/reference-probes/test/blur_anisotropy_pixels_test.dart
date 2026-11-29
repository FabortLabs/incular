import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Stripes extends CustomPainter {
  const _Stripes(this.vertical);
  final bool vertical;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint();
    for (var i = 0; i < 32; i++) {
      final offset = i.toDouble();
      paint.color = i.isEven ? const Color(0xffff0000) : const Color(0xff0000ff);
      canvas.drawRect(
        vertical
            ? Rect.fromLTWH(offset, 0, 1, size.height)
            : Rect.fromLTWH(0, offset, size.width, 1),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_Stripes oldDelegate) => vertical != oldDelegate.vertical;
}

void main() {
  testWidgets('A one-axis blur leaves individual texels on the inactive axis sharp', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    for (final mode in [ui.TileMode.clamp, ui.TileMode.decal]) {
      for (final vertical in <bool>[true, false]) {
        for (final sigma in <double>[0, 1, 16]) {
          await tester.pumpWidget(
            Center(
              child: RepaintBoundary(
                key: key,
                child: SizedBox.square(
                  dimension: 128,
                  child: Center(
                    child: ImageFiltered(
                      imageFilter: ui.ImageFilter.blur(
                        sigmaX: vertical ? 0 : sigma,
                        sigmaY: vertical ? sigma : 0,
                        tileMode: mode,
                      ),
                      child: CustomPaint(
                        size: vertical ? const Size(32, 112) : const Size(112, 32),
                        painter: _Stripes(vertical),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
          await tester.runAsync(() async {
            final image = await boundary.toImage();
            final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
            expect((image.width, image.height), (128, 128));
            for (final outside in [47, 80]) {
              final x = vertical ? outside : 64;
              final y = vertical ? 64 : outside;
              expect(data.getUint32((y * 128 + x) * 4), 0);
            }
            for (var i = 0; i < 32; i++) {
              final x = vertical ? 48 + i : 64;
              final y = vertical ? 64 : 48 + i;
              expect(
                data.getUint32((y * 128 + x) * 4),
                i.isEven ? 0xff0000ff : 0x0000ffff,
                reason: 'sigma=$sigma vertical=$vertical stripe=$i',
              );
            }
            image.dispose();
          });
        }
      }
    }
  });
}
