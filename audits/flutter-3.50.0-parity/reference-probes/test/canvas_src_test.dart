import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'Canvas source replacement respects shape and AA, not source alpha',
    () async {
      final p = ui.Path()
        ..moveTo(8, 8)
        ..lineTo(24, 8)
        ..lineTo(8, 24)
        ..close();
      for (final (color, filter, inside, edge) in [
        (const ui.Color(0x00ff0000), null, [0, 0, 0, 0], [12, 24, 36, 64]),
        (const ui.Color(0x60f02080), null, [90, 12, 48, 96], [57, 30, 60, 112]),
        (
          const ui.Color(0xffff0000),
          const ui.ColorFilter.matrix([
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
          ]),
          [0, 0, 0, 0],
          [12, 24, 36, 64],
        ),
      ]) {
        final r = ui.PictureRecorder();
        final c = ui.Canvas(r)
          ..drawColor(const ui.Color(0x80306090), ui.BlendMode.src);
        c.drawPath(
          p,
          ui.Paint()
            ..color = color
            ..colorFilter = filter
            ..blendMode = ui.BlendMode.src,
        );
        final pic = r.endRecording();
        final img = await pic.toImage(32, 32);
        final data = (await img.toByteData(format: ui.ImageByteFormat.rawRgba))!
            .buffer
            .asUint8List();
        List<int> at(int x, int y) =>
            data.sublist((y * 32 + x) * 4, (y * 32 + x) * 4 + 4);
        expect(at(11, 11), inside);
        expect(at(15, 16), edge);
        expect(at(22, 22), [24, 48, 72, 128]);
        expect(at(2, 2), [24, 48, 72, 128]);
        img.dispose();
        pic.dispose();
      }
    },
  );
}
