// The exact same outline is captured on its original plane and when projected.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'Capture compound stroke before and after perspective projection',
    () async {
      final output = Platform.environment['INCULAR_PROJECTED_COMPOUND_DIR'];
      const size = (64, 48);
      const perspective = 0.018;
      const xOffset = 6.0;
      const yOffset = 9.25;
      const rect = ui.Rect.fromLTRB(10, 9, 52, 33);
      final path = ui.Path()
        ..addRect(rect)
        ..addPolygon([rect.topRight, rect.bottomLeft], false)
        ..addPolygon([rect.topLeft, rect.bottomRight], false);
      for (final projected in [false, true]) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        if (projected) {
          canvas.transform(
            Float64List.fromList([
              1,
              0,
              0,
              0,
              xOffset * perspective,
              1 + yOffset * perspective,
              0,
              perspective,
              0,
              0,
              1,
              0,
              xOffset,
              yOffset,
              0,
              1,
            ]),
          );
        }
        canvas.drawPath(
          path,
          ui.Paint()
            ..color = const ui.Color(0xff000000)
            ..style = ui.PaintingStyle.stroke
            ..strokeWidth = 2,
        );
        final picture = recorder.endRecording();
        try {
          final image = await picture.toImage(size.$1, size.$2);
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            final rgba = data.buffer.asUint8List(
              data.offsetInBytes,
              data.lengthInBytes,
            );
            int alpha(int x, int y) => rgba[(y * size.$1 + x) * 4 + 3];
            // Open pockets stay transparent; both diagonals and the
            // rectangular outline contribute to the same painted path.
            if (projected) {
              expect([alpha(48, 23), alpha(31, 20), alpha(44, 27)], [0, 0, 0]);
              expect(alpha(16, 17), 255);
              expect(
                [alpha(22, 25), alpha(19, 16), alpha(31, 29), alpha(31, 30)],
                [18, 192, 128, 64],
              );
            } else {
              expect([alpha(14, 20), alpha(48, 20), alpha(31, 10)], [0, 0, 0]);
              expect(
                [alpha(16, 12), alpha(16, 29), alpha(52, 33)],
                [255, 255, 255],
              );
              expect(alpha(37, 18), 81);
            }
            final state = projected ? 'projected' : 'flat';
            if (output != null) {
              File('$output/flutter_$state.rgba').writeAsBytesSync(rgba);
            }
          } finally {
            image.dispose();
          }
        } finally {
          picture.dispose();
        }
      }
    },
  );
}
