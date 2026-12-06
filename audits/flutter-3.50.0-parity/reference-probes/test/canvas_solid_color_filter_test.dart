import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> capture(
  int kind,
  ui.Color color,
  ui.ColorFilter filter,
) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  const rect = ui.Rect.fromLTWH(10.5, 10, 20, 20);
  final paint = ui.Paint()
    ..color = color
    ..strokeWidth = 6
    ..colorFilter = filter;
  switch (kind) {
    case 0:
      canvas.drawPath(ui.Path()..addRect(rect), paint);
    case 1:
      canvas.drawRect(rect, paint);
    case 2:
      canvas.drawRRect(
        ui.RRect.fromRectAndRadius(rect, const ui.Radius.circular(5)),
        paint,
      );
    case 3:
      canvas.drawOval(rect, paint);
    case 4:
      canvas.drawLine(const ui.Offset(10, 15), const ui.Offset(30, 15), paint);
    case 5:
      canvas.drawPoints(ui.PointMode.points, const [ui.Offset(15, 15)], paint);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(40, 40);
  final rgba = (await image.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return rgba;
}

List<int> pixel(Uint8List data, int x, int y) {
  final at = (y * 40 + x) * 4;
  return data.sublist(at, at + 4);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Canvas solid source filters precede geometric coverage', () async {
    const swap = ui.ColorFilter.matrix([
      0,
      0,
      1,
      0,
      0,
      0,
      1,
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
      1,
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
    for (var kind = 0; kind < 6; ++kind) {
      final image = await capture(kind, const ui.Color(0xff306090), swap);
      expect(pixel(image, 15, 15), [144, 96, 48, 255], reason: 'kind $kind');
      expect(pixel(image, 0, 0), [0, 0, 0, 0], reason: 'kind $kind');
    }
    final madeOpaque = await capture(1, const ui.Color(0x00ff0000), opaque);
    expect(pixel(madeOpaque, 15, 15), [0, 0, 0, 255]);
    expect(pixel(madeOpaque, 10, 15), [0, 0, 0, 128]);
    expect(pixel(madeOpaque, 9, 15), [0, 0, 0, 0]);
    final semi = await capture(
      0,
      const ui.Color(0x80306090),
      const ui.ColorFilter.mode(ui.Color(0xff20e040), ui.BlendMode.srcIn),
    );
    expect(pixel(semi, 15, 15), [32, 223, 64, 128]);
    final gamma = await capture(
      0,
      const ui.Color(0xff808080),
      const ui.ColorFilter.srgbToLinearGamma(),
    );
    expect(pixel(gamma, 15, 15), [55, 55, 55, 255]);
  });
}
