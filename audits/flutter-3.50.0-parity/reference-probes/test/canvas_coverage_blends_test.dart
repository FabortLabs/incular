import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(
  ui.BlendMode mode,
  ui.Color backdrop, {
  bool softClip = false,
}) async {
  final triangle = ui.Path()
    ..moveTo(8, 8)
    ..lineTo(24, 8)
    ..lineTo(8, 24)
    ..close();
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)..drawColor(backdrop, ui.BlendMode.src);
  final paint = ui.Paint()
    ..color = const ui.Color(0x60f02080)
    ..blendMode = mode;
  if (softClip) {
    canvas.save();
    canvas.clipRRect(ui.RRect.fromLTRBR(8.5, 8, 24.5, 24, ui.Radius.zero));
    canvas.drawRect(const ui.Rect.fromLTRB(0, 0, 32, 32), paint);
    canvas.restore();
  } else {
    canvas.drawPath(triangle, paint);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(32, 32);
  final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
      .buffer
      .asUint8List();
  image.dispose();
  picture.dispose();
  return bytes;
}

List<int> at(Uint8List bytes, int x, int y) {
  final i = (y * 32 + x) * 4;
  return bytes.sublist(i, i + 4);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'Canvas covered blending preserves unpainted destination pixels',
    () async {
      for (final (mode, inside, edge, opaque) in [
        (
          ui.BlendMode.dstOver,
          [69, 54, 96, 176],
          [47, 51, 84, 152],
          [48, 96, 144, 255],
        ),
        (
          ui.BlendMode.srcATop,
          [60, 36, 69, 128],
          [42, 42, 71, 128],
          [120, 72, 138, 255],
        ),
        (
          ui.BlendMode.xor,
          [60, 36, 69, 128],
          [42, 42, 70, 128],
          [30, 60, 90, 159],
        ),
      ]) {
        final faded = await read(mode, const ui.Color(0x80306090));
        final solid = await read(mode, const ui.Color(0xff306090));
        expect(at(faded, 22, 22), [24, 48, 72, 128], reason: '$mode');
        expect(at(solid, 22, 22), [48, 96, 144, 255], reason: '$mode');
        final clipped = await read(
          mode,
          const ui.Color(0x80306090),
          softClip: true,
        );
        expect(at(clipped, 7, 11), [
          24,
          48,
          72,
          128,
        ], reason: '$mode clip outside');
        for (final (actual, wanted) in [
          (at(clipped, 8, 11), edge),
          (at(faded, 11, 11), inside),
          (at(faded, 15, 16), edge),
          (at(solid, 11, 11), opaque),
        ]) {
          for (var i = 0; i < 4; i++) {
            expect(
              actual[i],
              closeTo(wanted[i], 1),
              reason: '$mode: $actual vs $wanted',
            );
          }
        }
      }
    },
  );
}
