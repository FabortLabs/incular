import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Standalone painter draws the fitted track and thumb radii', (
    tester,
  ) async {
    const size = Size(600, 10);
    final output = Platform.environment['INCULAR_SCROLLBAR_RADIUS_DIR'];
    if (output != null) Directory(output).createSync(recursive: true);
    for (final track in [false, true]) {
      final painter = ScrollbarPainter(
        color: const Color(0xff123456),
        trackColor: track ? const Color(0xffaf365a) : const Color(0x00000000),
        textDirection: TextDirection.ltr,
        thickness: 2.5,
        radius: const Radius.circular(3),
        trackRadius: const Radius.circular(2),
        minLength: 3.5,
        minOverscrollLength: 3.5,
        fadeoutOpacityAnimation: kAlwaysCompleteAnimation,
      );
      painter.update(
        FixedScrollMetrics(
          minScrollExtent: 0,
          maxScrollExtent: 100000,
          pixels: 0,
          viewportDimension: 10,
          axisDirection: AxisDirection.down,
          devicePixelRatio: 3,
        ),
        AxisDirection.down,
      );
      try {
        for (final ratio in [1, 3]) {
          final recorder = ui.PictureRecorder();
          final canvas = Canvas(recorder)..scale(ratio.toDouble());
          painter.paint(canvas, size);
          final picture = recorder.endRecording();
          await tester.runAsync(() async {
            final image = await picture.toImage(600 * ratio, 10 * ratio);
            try {
              final rgba = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              int argb(int x, int y) {
                final i = (y * ratio * image.width + x * ratio) * 4;
                return rgba.getUint8(i + 3) << 24 |
                    rgba.getUint8(i) << 16 |
                    rgba.getUint8(i + 1) << 8 |
                    rgba.getUint8(i + 2);
              }

              expect(argb(400, 1), 0);
              expect(argb(598, 1), 0xff123456);
              expect(argb(598, 6), track ? 0xffaf365a : 0);
              if (output != null) {
                final png = (await image.toByteData(
                  format: ui.ImageByteFormat.png,
                ))!;
                File('$output/track-$track-$ratio.png')
                    .writeAsBytesSync(png.buffer.asUint8List());
              }
            } finally {
              image.dispose();
              picture.dispose();
            }
          });
        }
      } finally {
        painter.dispose();
      }
    }
  });
}
