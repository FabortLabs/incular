import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> frame(
  ui.PaintingStyle style,
  double angle,
  double sweep,
  bool center,
  double width,
) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  canvas.drawArc(
    const ui.Rect.fromLTWH(12, 16, 40, 24),
    angle,
    sweep,
    center,
    ui.Paint()
      ..color = const ui.Color(0xffffffff)
      ..style = style
      ..strokeWidth = width,
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(64, 56);
  final bytes = (await image.toByteData())!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('canvas arc paint includes only the requested sector edges', () async {
    const fill = ui.PaintingStyle.fill;
    const stroke = ui.PaintingStyle.stroke;
    const quarter = math.pi / 2;
    const turn = 2 * math.pi;
    for (final (style, angle, sweep, center, width, inside, outside) in [
      (
        fill,
        0.0,
        quarter,
        false,
        2.0,
        [(49, 31), (45, 34)],
        [(42, 28), (32, 34), (39, 32), (44, 20)],
      ),
      (
        fill,
        0.0,
        quarter,
        true,
        2.0,
        [(49, 31), (45, 34), (39, 32), (40, 30)],
        [(44, 20), (28, 27)],
      ),
      (
        stroke,
        0.0,
        quarter,
        false,
        2.0,
        [(51, 29)],
        [(42, 28), (32, 34), (40, 30), (47, 28)],
      ),
      (
        stroke,
        0.0,
        quarter,
        true,
        2.0,
        [(42, 28), (32, 34), (47, 28), (51, 29)],
        [(45, 34), (40, 30), (44, 20)],
      ),
      (
        stroke,
        0.0,
        turn,
        false,
        2.0,
        [(12, 28), (32, 16), (32, 39), (51, 28)],
        [(32, 28), (42, 28), (32, 34)],
      ),
      (
        stroke,
        0.0,
        turn,
        true,
        2.0,
        [(42, 28), (12, 28), (32, 16), (32, 39), (51, 28)],
        [(32, 34), (39, 32)],
      ),
      (
        fill,
        0.0,
        0.0,
        true,
        2.0,
        <(int, int)>[],
        [(32, 28), (42, 28), (51, 28)],
      ),
      (
        stroke,
        0.0,
        0.0,
        true,
        2.0,
        <(int, int)>[],
        [(32, 28), (42, 28), (51, 28)],
      ),
      (
        stroke,
        0.0,
        quarter,
        false,
        45.0,
        [(42, 30), (49, 31), (45, 34), (39, 32)],
        [(44, 20), (28, 27)],
      ),
    ]) {
      final bytes = await frame(style, angle, sweep, center, width);
      for (final (x, y) in inside) {
        expect(
          bytes[(y * 64 + x) * 4 + 3],
          greaterThanOrEqualTo(180),
          reason: '$style $sweep $center $width at $x,$y',
        );
      }
      for (final (x, y) in outside) {
        expect(
          bytes[(y * 64 + x) * 4 + 3],
          lessThanOrEqualTo(20),
          reason: '$style $sweep $center $width at $x,$y',
        );
      }
      if (sweep == 0) {
        expect(bytes.every((byte) => byte == 0), isTrue);
      }
    }
  });
}
