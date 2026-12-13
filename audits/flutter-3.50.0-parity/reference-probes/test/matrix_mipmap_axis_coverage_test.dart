import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Matrix mip edge coverage along scaled and unscaled axes', () async {
    for (final (sx, sy) in <(double, double)>[(0.25, 1), (0.5, 0.5)]) {
      final matrix = Float64List.fromList([sx, 0, 0, 0, 0, sy, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      const source = ui.Rect.fromLTWH(0, 0, 32, 16);
      canvas.saveLayer(source, ui.Paint()..imageFilter = ui.ImageFilter.matrix(matrix));
      canvas.drawRect(
        source,
        ui.Paint()
          ..isAntiAlias = false
          ..color = const ui.Color(0xff0000ff),
      );
      canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(40, 24);
      final pixels = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
      final edge = <(int, int)>[
        (0, 0),
        (1, 0),
        (1, 1),
        (1, 7),
        (1, 8),
        (1, 15),
        (1, 16),
        (7, 1),
        (8, 1),
        (15, 1),
        (16, 1),
      ];
      final alpha = <int>[for (final (x, y) in edge) pixels.getUint8((y * 40 + x) * 4 + 3)];
      expect(
        alpha,
        sy == 1
            ? <int>[255, 255, 255, 255, 255, 255, 0, 255, 0, 0, 0]
            : <int>[255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 0],
      );
      image.dispose();
      picture.dispose();
    }
  });
}
