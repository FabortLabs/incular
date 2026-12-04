// Separate coverage from layer isolation on a five-edge concave path.
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const _width = 18;
const _red = ui.Color(0xffff0000);
const _white = ui.Color(0xffffffff);
const _clear = [0, 0, 0, 0];
const _full = [255, 255, 255, 255];
const _concave = <ui.Offset>[
  ui.Offset(2, 2),
  ui.Offset(14, 2),
  ui.Offset(14, 14),
  ui.Offset(8, 8),
  ui.Offset(2, 14),
];

void main() {
  testWidgets('Concave contour distinguishes hard, AA and saved coverage', (
    tester,
  ) async {
    await tester.runAsync(() async {
      for (final reverse in [false, true]) {
        final path = ui.Path()
          ..addPolygon(reverse ? _concave.reversed.toList() : _concave, true);
        for (final mode in ['hard', 'aa', 'saved']) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)
            ..clipPath(path, doAntiAlias: mode != 'hard');
          if (mode == 'saved') canvas.saveLayer(null, ui.Paint());
          canvas.drawPaint(ui.Paint()..color = _red);
          canvas.drawPaint(ui.Paint()..color = _white);
          if (mode == 'saved') canvas.restore();
          final picture = recorder.endRecording();
          final image = await picture.toImage(_width, _width);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          List<int> pixel(int x, int y) => List.generate(
            4,
            (channel) => data.getUint8(4 * (y * _width + x) + channel),
          );
          expect(pixel(7, 7), _full);
          expect(pixel(8, 12), _clear);
          expect(pixel(1, 2), _clear);
          final edge = pixel(5, 10);
          if (mode == 'hard') {
            expect(edge, anyOf(equals(_full), equals(_clear)));
          } else if (mode == 'aa') {
            expect(edge, [255, 175, 175, 202]);
          } else {
            expect(edge, [255, 255, 255, 139]);
          }
          image.dispose();
          picture.dispose();
        }
      }
    });
  });
}
