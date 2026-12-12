import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('The software rasterizer rounds fractional rectangle edge coverage', () async {
    const fractions = <double>[1 / 16, 1 / 8, 1 / 4, 1 / 2, 3 / 4, 7 / 8, 15 / 16, 0.1, 1 / 3, 0.9];
    const size = (20, 64);
    final recorder = ui.PictureRecorder();
    final canvas = ui.Canvas(recorder);
    for (var i = 0; i < fractions.length; i++) {
      final y = 2.0 + 5 * i;
      final top = y + 1 - fractions[i];
      canvas.drawRect(
        ui.Rect.fromLTRB(2, top, 6, y + 3),
        ui.Paint()..color = const ui.Color(0xffff0000),
      );
      canvas.drawRect(
        ui.Rect.fromLTRB(10, top, 14, y + 3),
        ui.Paint()..color = const ui.Color(0x80ff0000),
      );
    }
    final red = ui.Paint()..color = const ui.Color(0xffff0000);
    canvas.drawRect(const ui.Rect.fromLTRB(2, 54, 6, 56.75), red);
    canvas.drawRect(const ui.Rect.fromLTRB(2, 56.75, 6, 59), red);
    final picture = recorder.endRecording();
    final image = await picture.toImage(size.$1, size.$2);
    final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
    List<int> sample(int x) => [
      for (var i = 0; i < fractions.length; i++) data.getUint8(((2 + i * 5) * size.$1 + x) * 4 + 3),
    ];
    expect(sample(3), <int>[16, 32, 64, 128, 192, 224, 240, 26, 85, 230]);
    expect(sample(11), <int>[8, 16, 32, 64, 96, 112, 120, 13, 43, 115]);
    expect(data.getUint8((56 * size.$1 + 3) * 4 + 3), 208);
    image.dispose();
    picture.dispose();
  });
}
