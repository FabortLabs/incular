import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(
  double width,
  double height,
  ui.PaintingStyle style, [
  double? radius,
]) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  final paint = ui.Paint()
    ..color = const ui.Color(0xffffffff)
    ..style = style
    ..strokeWidth = 4;
  if (radius == null) {
    canvas.drawOval(
      ui.Rect.fromLTWH(26 - width / 2, 22 - height / 2, width, height),
      paint,
    );
  } else {
    canvas.drawCircle(const ui.Offset(26, 22), radius, paint);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(54, 46);
  final bytes = (await image.toByteData())!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

int alpha(Uint8List bytes, (int, int) point) =>
    bytes[(point.$2 * 54 + point.$1) * 4 + 3];

int painted(Uint8List bytes) {
  var count = 0;
  for (var i = 3; i < bytes.length; i += 4) {
    if (bytes[i] != 0) {
      count++;
    }
  }
  return count;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Canvas ovals, strokes and collapsed axes', () async {
    const fill = ui.PaintingStyle.fill;
    const stroke = ui.PaintingStyle.stroke;
    for (final style in [fill, stroke]) {
      final oval = await read(34, 24, style);
      final reflected = await read(-34, 24, style);
      expect(reflected, orderedEquals(oval));
      final circle = await read(0, 0, style, 12);
      final same = await read(24, 24, style);
      expect(circle, orderedEquals(same));
      for (final (image, inside, outside)
          in style == fill
              ? [
                  (
                    oval,
                    [(26, 22), (12, 22), (26, 13)],
                    [(8, 22), (10, 13), (26, 9)],
                  ),
                  (
                    circle,
                    [(26, 22), (16, 22), (26, 13)],
                    [(12, 22), (42, 22), (26, 9)],
                  ),
                ]
              : [
                  (
                    oval,
                    [(8, 22), (10, 22), (26, 9)],
                    [(26, 22), (16, 22), (26, 13)],
                  ),
                  (
                    circle,
                    [(12, 22), (26, 9), (26, 11)],
                    [(26, 22), (42, 22), (26, 13)],
                  ),
                ]) {
        for (final point in inside) {
          expect(alpha(image, point), greaterThanOrEqualTo(180));
        }
        for (final point in outside) {
          expect(alpha(image, point), lessThanOrEqualTo(20));
        }
      }
      for (final radius in [null, 0.0, -12.0]) {
        expect(painted(await read(0, 0, style, radius)), 0);
      }
    }
    for (final (w, h) in [(34.0, 0.0), (0.0, 24.0)]) {
      final filled = await read(w, h, fill);
      final stroked = await read(w, h, stroke);
      expect(painted(filled), 0);
      expect(alpha(stroked, (26, 22)), 255);
      expect(painted(stroked), (w + h) * 4);
    }
  });
}
