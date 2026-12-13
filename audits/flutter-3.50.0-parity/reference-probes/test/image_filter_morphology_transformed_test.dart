import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Anisotropic dilation follows the filter axes under rotation', () async {
    for (final enabled in <bool>[false, true]) {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      canvas.translate(20, 20);
      canvas.rotate(math.pi / 4);
      canvas.saveLayer(
        const ui.Rect.fromLTRB(-16, -16, 16, 16),
        ui.Paint()..imageFilter = enabled ? ui.ImageFilter.dilate(radiusX: 5, radiusY: 0.24) : null,
      );
      canvas.drawRect(
        const ui.Rect.fromLTRB(-5, -3, 5, 3),
        ui.Paint()..color = const ui.Color(0xff508050),
      );
      canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(40, 40);
      final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
      int alpha(int x, int y) => data.getUint8((y * image.width + x) * 4 + 3);
      expect(alpha(20, 20), 255);
      for (final (x, y) in <(int, int)>[(25, 25), (26, 26), (13, 13)]) {
        expect(alpha(x, y), enabled ? 255 : 0);
      }
      for (final (x, y) in <(int, int)>[(27, 27), (25, 15), (20, 26), (26, 20)]) {
        expect(alpha(x, y), 0);
      }
      image.dispose();
      picture.dispose();
    }
  });
  test('Axis scale applies before resolving physical morphology radii', () async {
    for (final dilate in <bool>[true, false]) {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      canvas.translate(20, 20);
      canvas.scale(2);
      final filter = dilate
          ? ui.ImageFilter.dilate(radiusX: 1.26, radiusY: 0.24)
          : ui.ImageFilter.erode(radiusX: 1.26, radiusY: 0.24);
      canvas.saveLayer(const ui.Rect.fromLTRB(-16, -16, 16, 16), ui.Paint()..imageFilter = filter);
      canvas.drawRect(
        const ui.Rect.fromLTRB(-5, -3, 5, 3),
        ui.Paint()..color = const ui.Color(0xff508050),
      );
      canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(40, 40);
      final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
      final reach = dilate ? 3 : -3;
      for (var y = 0; y < 40; y++) {
        for (var x = 0; x < 40; x++) {
          final covered = x >= 10 - reach && x < 30 + reach && y >= 14 && y < 26;
          expect(data.getUint32((y * 40 + x) * 4), covered ? 0x508050ff : 0, reason: '($x,$y)');
        }
      }
      image.dispose();
      picture.dispose();
    }
  });
}
