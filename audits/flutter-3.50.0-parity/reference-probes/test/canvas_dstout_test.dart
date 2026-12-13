import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const backdrop = ui.Color(0xff286098);

Future<Uint8List> read(ui.Paint paint, {bool rectangle = false}) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  canvas.drawColor(backdrop, ui.BlendMode.src);
  if (rectangle) {
    canvas.drawRect(const ui.Rect.fromLTRB(8, 8, 24, 24), paint);
  } else {
    final triangle = ui.Path()
      ..moveTo(8, 8)
      ..lineTo(24, 8)
      ..lineTo(8, 24)
      ..close();
    canvas.drawPath(triangle, paint);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(32, 32);
  final bytes = (await image.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

List<int> pixel(Uint8List bytes, int x, int y) {
  final start = (y * 32 + x) * 4;
  return bytes.sublist(start, start + 4);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Canvas DstOut limits the filtered source to the path', () async {
    const toZero = ui.ColorFilter.matrix([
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
      0,
    ]);
    const toOpaque = ui.ColorFilter.matrix([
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
    for (final (source, filter, alpha, edge) in [
      (const ui.Color(0xffff0000), null, 0, 127),
      (const ui.Color(0xffff0000), toZero, 255, 255),
      (const ui.Color(0x00ff0000), toOpaque, 0, 127),
      (const ui.Color(0x60ff0000), null, 159, 207),
    ]) {
      final paint = ui.Paint()
        ..color = source
        ..colorFilter = filter
        ..blendMode = ui.BlendMode.dstOut;
      final triangle = await read(paint);
      expect(pixel(triangle, 11, 11).last, alpha);
      expect(pixel(triangle, 22, 22), [40, 96, 152, 255]);
      expect(pixel(triangle, 2, 2), [40, 96, 152, 255]);
      expect(pixel(triangle, 15, 16).last, edge);
      if (alpha == 255) {
        for (var i = 0; i < triangle.length; i += 4) {
          expect(triangle.sublist(i, i + 4), [40, 96, 152, 255]);
        }
      }
      final rect = await read(paint, rectangle: true);
      expect(pixel(rect, 11, 11).last, alpha);
      expect(pixel(rect, 22, 22).last, alpha);
      expect(pixel(rect, 2, 2), [40, 96, 152, 255]);
    }
  });

  test('DstOut uses the filtered alpha of an interpolated gradient', () async {
    final fade = ui.Gradient.linear(
      const ui.Offset(8, 0),
      const ui.Offset(25, 0),
      const [ui.Color(0x00000000), ui.Color(0xffffffff)],
    );
    const halfAlpha = ui.ColorFilter.matrix([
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
      .5,
      0,
    ]);
    final bytes = await read(
      ui.Paint()
        ..shader = fade
        ..colorFilter = halfAlpha
        ..blendMode = ui.BlendMode.dstOut,
      rectangle: true,
    );
    expect(pixel(bytes, 16, 11).last, closeTo(191, 1));
    expect(pixel(bytes, 2, 2), [40, 96, 152, 255]);
  });
  test(
    'Clear, Dst, and DstIn preserve pixels outside their geometry',
    () async {
      const zero = ui.ColorFilter.matrix([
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
        0,
      ]);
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
      for (final (mode, source, filter, coverage, halfCovered) in [
        (ui.BlendMode.dstIn, const ui.Color(0x60ff0000), null, 96, 176),
        (ui.BlendMode.dstIn, const ui.Color(0xffffffff), zero, 0, 127),
        (ui.BlendMode.dstIn, const ui.Color(0x00ff0000), opaque, 255, 255),
        (ui.BlendMode.clear, const ui.Color(0x00000000), zero, 0, 127),
        (ui.BlendMode.dst, const ui.Color(0xffffffff), opaque, 255, 255),
      ]) {
        final paint = ui.Paint()
          ..color = source
          ..colorFilter = filter
          ..blendMode = mode;
        final triangle = await read(paint);
        expect(pixel(triangle, 11, 11).last, coverage, reason: '$mode');
        expect(pixel(triangle, 22, 22), [40, 96, 152, 255], reason: '$mode');
        expect(
          pixel(triangle, 15, 16).last,
          closeTo(halfCovered, 1),
          reason: '$mode',
        );
        final rect = await read(paint, rectangle: true);
        expect(pixel(rect, 22, 22).last, coverage, reason: '$mode');
        expect(pixel(rect, 2, 2), [40, 96, 152, 255], reason: '$mode');
      }
    },
  );
}
