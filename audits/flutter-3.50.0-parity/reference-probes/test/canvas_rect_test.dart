import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(
  ui.Rect rect,
  ui.PaintingStyle style, {
  bool rounded = false,
}) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  final paint = ui.Paint()
    ..color = const ui.Color(0xffffffff)
    ..style = style
    ..strokeWidth = 4;
  if (rounded) {
    canvas.drawRRect(ui.RRect.fromRectAndRadius(rect, ui.Radius.zero), paint);
  } else {
    canvas.drawRect(rect, paint);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(54, 46);
  final bytes = (await image.toByteData())!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

int alpha(Uint8List bytes, int x, int y) => bytes[(y * 54 + x) * 4 + 3];

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'Canvas rectangle paint matches the entire integer-aligned geometry',
    () async {
      const rect = ui.Rect.fromLTRB(9, 10, 43, 34);
      for (final style in ui.PaintingStyle.values) {
        final normal = await read(rect, style);
        final reflected = await read(
          const ui.Rect.fromLTRB(43, 10, 9, 34),
          style,
        );
        final zeroRounded = await read(rect, style, rounded: true);
        final flat = await read(const ui.Rect.fromLTRB(9, 22, 43, 22), style);
        final point = await read(const ui.Rect.fromLTRB(26, 22, 26, 22), style);
        expect(reflected, orderedEquals(normal));
        expect(zeroRounded, orderedEquals(normal));
        expect(point.every((value) => value == 0), isTrue);
        for (var y = 0; y < 46; y++) {
          for (var x = 0; x < 54; x++) {
            final visible = style == ui.PaintingStyle.fill
                ? x >= 9 && x < 43 && y >= 10 && y < 34
                : x >= 7 &&
                      x < 45 &&
                      y >= 8 &&
                      y < 36 &&
                      !(x >= 11 && x < 41 && y >= 12 && y < 32);
            expect(
              alpha(normal, x, y),
              visible ? 255 : 0,
              reason: '$style $x,$y',
            );
            final flatVisible =
                style == ui.PaintingStyle.stroke &&
                x >= 9 &&
                x < 43 &&
                y >= 20 &&
                y < 24;
            expect(
              alpha(flat, x, y),
              flatVisible ? 255 : 0,
              reason: '$style flat $x,$y',
            );
          }
        }
      }
    },
  );
}
