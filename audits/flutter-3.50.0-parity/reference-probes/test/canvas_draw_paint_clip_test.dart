import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  for (final quarterTurn in [false, true]) {
    test(
      'drawPaint ignores stroke style and maps its shader, rotate=$quarterTurn',
      () async {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        canvas.drawColor(const ui.Color(0xff002040), ui.BlendMode.src);
        canvas.clipRect(
          const ui.Rect.fromLTWH(2, 1, 12, 10),
          doAntiAlias: false,
        );
        canvas.translate(4, 0);
        if (quarterTurn) {
          canvas.rotate(math.pi / 2);
        }
        canvas.drawPaint(
          ui.Paint()
            ..style = ui.PaintingStyle.stroke
            ..strokeWidth = 5
            ..shader = ui.Gradient.linear(
              ui.Offset.zero,
              const ui.Offset(8, 0),
              const [ui.Color(0xff000000), ui.Color(0xffffffff)],
            ),
        );
        final picture = recorder.endRecording();
        final image = await picture.toImage(16, 12);
        final rgba = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!.buffer.asUint8List();
        for (var y = 0; y < 12; y++) {
          for (var x = 0; x < 16; x++) {
            final start = 4 * (y * 16 + x);
            final actual = rgba.sublist(start, start + 4);
            if (x < 2 || x >= 14 || y == 0 || y == 11) {
              expect(actual, [0, 32, 64, 255], reason: 'outside at ($x,$y)');
            } else {
              final localX = quarterTurn ? y + 0.5 : x + 0.5 - 4;
              final c = ((localX / 8).clamp(0.0, 1.0) * 255).round();
              // Skia may dither a grayscale ramp by one intensity unit.
              for (final v in actual.take(3)) {
                expect(v, closeTo(c, 1), reason: 'inside at ($x,$y)');
              }
              expect(actual.last, 255);
            }
          }
        }
        image.dispose();
        picture.dispose();
      },
    );
  }

  test(
    'drawPaint applies a shader color filter before Source replacement',
    () async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder)
        ..drawColor(const ui.Color(0xff002040), ui.BlendMode.src)
        ..clipRect(const ui.Rect.fromLTWH(2, 1, 12, 10), doAntiAlias: false)
        ..translate(4, 0);
      canvas.drawPaint(
        ui.Paint()
          ..shader = ui.Gradient.linear(
            ui.Offset.zero,
            const ui.Offset(8, 0),
            const [ui.Color(0xff000000), ui.Color(0xffffffff)],
          )
          ..colorFilter = const ui.ColorFilter.mode(
            ui.Color(0xff229944),
            ui.BlendMode.srcIn,
          )
          ..blendMode = ui.BlendMode.src,
      );
      final picture = recorder.endRecording();
      final image = await picture.toImage(16, 12);
      final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
          .buffer
          .asUint8List();
      for (var y = 0; y < 12; y++) {
        for (var x = 0; x < 16; x++) {
          final start = 4 * (y * 16 + x);
          final inside = x >= 2 && x < 14 && y >= 1 && y < 11;
          expect(
            rgba.sublist(start, start + 4),
            inside ? [34, 153, 68, 255] : [0, 32, 64, 255],
            reason: 'filtered pixel at ($x,$y)',
          );
        }
      }
      image.dispose();
      picture.dispose();
    },
  );

  test('a collapsed shader transform does not erase previous paint', () async {
    final recorder = ui.PictureRecorder();
    final canvas = ui.Canvas(recorder)
      ..drawColor(const ui.Color(0xff002040), ui.BlendMode.src)
      ..clipRect(const ui.Rect.fromLTWH(2, 1, 12, 10), doAntiAlias: false)
      ..scale(0, 1);
    canvas.drawPaint(
      ui.Paint()
        ..shader = ui.Gradient.linear(
          ui.Offset.zero,
          const ui.Offset(8, 0),
          const [ui.Color(0xff000000), ui.Color(0xffffffff)],
        ),
    );
    final picture = recorder.endRecording();
    final image = await picture.toImage(16, 12);
    final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
        .buffer
        .asUint8List();
    for (var i = 0; i < rgba.length; i += 4) {
      expect(rgba.sublist(i, i + 4), [
        0,
        32,
        64,
        255,
      ], reason: 'pixel ${i ~/ 4}');
    }
    image.dispose();
    picture.dispose();
  });
}
