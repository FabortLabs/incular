import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> read(int shape, ui.Offset shift) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)..translate(shift.dx, shift.dy);
  final paint = ui.Paint()
    ..shader = ui.Gradient.linear(
      const ui.Offset(10, 0),
      const ui.Offset(31, 0),
      const [ui.Color(0xff000000), ui.Color(0xffffffff)],
    );
  const rect = ui.Rect.fromLTWH(10, 10, 21, 20);
  final rounded = ui.RRect.fromRectAndRadius(rect, const ui.Radius.circular(4));
  switch (shape) {
    case 0:
      canvas.drawPath(ui.Path()..addRRect(rounded), paint);
    case 1:
      canvas.drawRect(rect, paint);
    case 2:
      canvas.drawRRect(rounded, paint);
  }
  final imagePicture = recorder.endRecording();
  final image = await imagePicture.toImage(44, 40);
  final bytes = (await image.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!.buffer.asUint8List();
  image.dispose();
  imagePicture.dispose();
  return bytes;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'Canvas shader coordinates are independent of the shape origin',
    () async {
      for (final shift in [ui.Offset.zero, const ui.Offset(3, 2)]) {
        for (var shape = 0; shape < 3; shape++) {
          final bytes = await read(shape, shift);
          for (final (x, c) in [
            (10, 6),
            (15, 67),
            (20, 128),
            (25, 188),
            (30, 249),
          ]) {
            final i = ((15 + shift.dy.toInt()) * 44 + x + shift.dx.toInt()) * 4;
            final sample = bytes.sublist(i, i + 4);
            final reason = 'shape $shape, shift $shift, x=$x';
            if (shape == 1 && shift == ui.Offset.zero) {
              expect(sample, [c, c, c, 255], reason: reason);
            } else {
              for (final channel in sample.take(3)) {
                expect(channel, closeTo(c, 1), reason: reason);
              }
              expect(sample.last, 255, reason: reason);
            }
          }
        }
      }
    },
  );
}
