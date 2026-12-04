import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(ui.Paint source, bool softlyClipped) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..drawColor(const ui.Color(0x80306090), ui.BlendMode.src);
  if (softlyClipped) {
    canvas.save();
    canvas.clipRRect(ui.RRect.fromLTRBAndCorners(8.5, 8, 24.5, 24));
    canvas.drawRect(const ui.Rect.fromLTRB(0, 0, 32, 32), source);
    canvas.restore();
  } else {
    canvas.drawPath(
      ui.Path()
        ..moveTo(8, 8)
        ..lineTo(24, 8)
        ..lineTo(8, 24)
        ..close(),
      source,
    );
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(32, 32);
  final pixels = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
      .buffer
      .asUint8List();
  image.dispose();
  picture.dispose();
  return pixels;
}

List<int> at(Uint8List bytes, int x, int y) {
  final i = (y * 32 + x) * 4;
  return bytes.sublist(i, i + 4);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('SrcIn reads destination alpha before replacing covered pixels', () {
    return check(ui.BlendMode.srcIn, [45, 6, 24, 48], [35, 27, 48, 88]);
  });
  test('DstAtop keeps destination color under weighted source coverage', () {
    return check(ui.BlendMode.dstATop, [54, 24, 51, 96], [39, 36, 62, 112]);
  });
}

Future<void> check(
  ui.BlendMode mode,
  List<int> sourceInterior,
  List<int> sourceEdge,
) async {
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
  for (final (color, filter, inside, edge) in [
    (const ui.Color(0x60f02080), null, sourceInterior, sourceEdge),
    (const ui.Color(0xffff0000), zero, [0, 0, 0, 0], [12, 24, 36, 64]),
  ]) {
    final paint = ui.Paint()
      ..color = color
      ..colorFilter = filter
      ..blendMode = mode;
    final triangle = await read(paint, false);
    final clip = await read(paint, true);
    expect(at(triangle, 22, 22), [24, 48, 72, 128]);
    expect(at(clip, 7, 11), [24, 48, 72, 128]);
    for (final (actual, wanted) in [
      (at(triangle, 11, 11), inside),
      (at(triangle, 15, 16), edge),
      (at(clip, 8, 11), edge),
    ]) {
      for (var i = 0; i < 4; i++) {
        expect(
          actual[i],
          closeTo(wanted[i], 1),
          reason: '$actual vs $wanted',
        );
      }
    }
  }
}
