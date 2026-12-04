import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(
  int kind,
  ui.Shader shader,
  ui.ColorFilter? filter,
) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  final paint = ui.Paint()
    ..shader = shader
    ..colorFilter = filter
    ..strokeWidth = 8;
  const rect = ui.Rect.fromLTRB(10, 10, 31, 30);
  switch (kind) {
    case 0:
      canvas.drawRect(rect, paint);
    case 1:
      canvas.drawPath(ui.Path()..addRect(rect), paint);
    case 2:
      canvas.drawRRect(
        ui.RRect.fromRectAndRadius(rect, const ui.Radius.circular(4)),
        paint,
      );
    case 3:
      canvas.drawLine(const ui.Offset(10, 15), const ui.Offset(31, 15), paint);
    case 4:
      final p = ui.Path()
        ..moveTo(8, 8)
        ..lineTo(24, 8)
        ..lineTo(8, 24)
        ..close();
      canvas.drawPath(p, paint);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(40, 40);
  final pixels = (await image.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return pixels;
}

List<int> pixel(Uint8List bytes, int x, int y) {
  final start = (y * 40 + x) * 4;
  return bytes.sublist(start, start + 4);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'Canvas filters the interpolated shader sample, not its stops',
    () async {
      final gradient = ui.Gradient.linear(
        const ui.Offset(10, 0),
        const ui.Offset(31, 0),
        const [ui.Color(0xff000000), ui.Color(0xffffffff)],
      );
      const clamp = ui.ColorFilter.matrix([
        2,
        0,
        0,
        0,
        -128,
        0,
        2,
        0,
        0,
        -128,
        0,
        0,
        2,
        0,
        -128,
        0,
        0,
        0,
        1,
        0,
      ]);
      for (final (filter, expected) in [
        (null, [0, 6, 67, 128, 188, 249, 0]),
        (const ui.ColorFilter.srgbToLinearGamma(), [0, 1, 14, 55, 128, 241, 0]),
        (clamp, [0, 0, 5, 127, 248, 255, 0]),
      ]) {
        for (var kind = 0; kind < 4; ++kind) {
          final bytes = await read(kind, gradient, filter);
          final columns = [5, 10, 15, 20, 25, 30, 33];
          for (var i = 0; i < columns.length; ++i) {
            final x = columns[i];
            final value = expected[i];
            final sample = pixel(bytes, x, 15);
            final reason = 'shape $kind, filter $filter, column $x';
            expect(sample.last, x < 10 || x >= 31 ? 0 : 255, reason: reason);
            for (final channel in sample.take(3)) {
              expect(channel, closeTo(value, 1), reason: reason);
            }
          }
        }
      }
    },
  );

  test('a filter that creates alpha still obeys path coverage', () async {
    final invisible = ui.Gradient.linear(
      const ui.Offset(8, 0),
      const ui.Offset(24, 0),
      const [ui.Color(0x00ff0000), ui.Color(0x000000ff)],
    );
    const opaque = ui.ColorFilter.matrix([
      1,
      0,
      0,
      0,
      0,
      0,
      1,
      0,
      0,
      0,
      0,
      0,
      1,
      0,
      0,
      0,
      0,
      0,
      0,
      255,
    ]);
    final bytes = await read(4, invisible, opaque);
    expect(pixel(bytes, 11, 11), [0, 0, 0, 255]);
    expect(pixel(bytes, 22, 22), [0, 0, 0, 0]);
    expect(pixel(bytes, 2, 2), [0, 0, 0, 0]);
    expect(pixel(bytes, 15, 16).last, closeTo(128, 2));
  });
}
