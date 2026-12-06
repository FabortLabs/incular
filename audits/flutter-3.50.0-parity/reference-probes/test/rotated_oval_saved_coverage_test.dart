import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<ByteData> capture(double radians, bool isolate) async {
  const oval = ui.Rect.fromLTWH(17, 19, 48, 29);
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..translate(64, 58)
    ..rotate(radians)
    ..translate(-40, -32)
    ..save()
    ..clipRRect(ui.RRect.fromRectXY(oval, 24, 14.5));
  if (isolate) canvas.saveLayer(oval, ui.Paint());
  canvas
    ..drawRect(
      const ui.Rect.fromLTWH(0, 0, 80, 64),
      ui.Paint()..color = const ui.Color(0xffff0000),
    )
    ..drawRect(
      const ui.Rect.fromLTWH(0, 0, 80, 64),
      ui.Paint()..color = const ui.Color(0xffffffff),
    );
  if (isolate) canvas.restore();
  canvas.restore();
  final picture = recorder.endRecording();
  final image = await picture.toImage(128, 128);
  try {
    return (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  for (final radians in [0.63, -0.63, 1.0]) {
    testWidgets(
      'Rotated oval save layer masks the composite once at $radians radians',
      (tester) async {
        final pair = (await tester.runAsync(
          () async =>
              (await capture(radians, false), await capture(radians, true)),
        ))!;
        final (each, saved) = pair;
        int at(int x, int y) => (y * 128 + x) * 4;
        expect(saved.getUint8(at(64, 58) + 3), 255);
        expect(saved.getUint8(3), 0);
        var redFringe = 0;
        var softEdge = 0;
        for (var i = 0; i < saved.lengthInBytes; i += 4) {
          final a = saved.getUint8(i + 3);
          if (a == 0 || a == 255) continue;
          softEdge++;
          expect(saved.getUint8(i), 255);
          expect(saved.getUint8(i + 1), 255);
          expect(saved.getUint8(i + 2), 255);
          if (each.getUint8(i + 1) < each.getUint8(i)) redFringe++;
        }
        expect(softEdge, greaterThan(50));
        expect(redFringe, greaterThan(25));
      },
    );
  }
}
