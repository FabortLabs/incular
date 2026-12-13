import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Hard oval clips expose exact binary scanline coverage', (
    tester,
  ) async {
    const width = 100;
    const height = 80;
    final results = <Object>[];
    await tester.runAsync(() async {
      for (final (name, rect) in [
        ('circle', const ui.Rect.fromLTWH(20, 0, 60, 60)),
        ('circle_x_quarter', const ui.Rect.fromLTWH(20.25, 0, 60, 60)),
        ('circle_y_half', const ui.Rect.fromLTWH(20, 0.5, 60, 60)),
        ('ellipse', const ui.Rect.fromLTWH(22.5, 10.25, 55, 35)),
        ('small', const ui.Rect.fromLTWH(43, 5.75, 14, 14)),
      ]) {
        for (final roundedRect in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          if (roundedRect) {
            canvas.clipRRect(
              ui.RRect.fromRectXY(rect, rect.width / 2, rect.height / 2),
              doAntiAlias: false,
            );
          } else {
            canvas.clipPath(ui.Path()..addOval(rect), doAntiAlias: false);
          }
          canvas.drawPaint(ui.Paint()..color = const ui.Color(0xff00ff00));
          final picture = recorder.endRecording();
          final image = await picture.toImage(width, height);
          final ByteData data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          image.dispose();
          picture.dispose();
          final rows = <List<int>>[];
          for (var y = 0; y < height; ++y) {
            final covered = <int>[];
            for (var x = 0; x < width; ++x) {
              final alpha = data.getUint8((y * width + x) * 4 + 3);
              expect(alpha, anyOf(0, 255));
              if (alpha == 255) {
                covered.add(x);
              }
            }
            if (covered.isNotEmpty) {
              expect(covered.length, covered.last - covered.first + 1);
              rows.add([y, covered.first, covered.last + 1]);
            }
          }
          expect(rows, isNotEmpty);
          if (name == 'circle') {
            expect(rows.firstWhere((row) => row[0] == 6), [6, 32, 68]);
            expect(rows.firstWhere((row) => row[0] == 11), [11, 27, 73]);
          }
          results.add({
            'name': name,
            'consumer': roundedRect ? 'rrect' : 'path',
            'rect': [rect.left, rect.top, rect.width, rect.height],
            'rows': rows,
          });
        }
      }
    });
    final output = Platform.environment['INCULAR_HARD_OVAL_SCAN_OUTPUT'];
    if (output != null) {
      File(output).writeAsStringSync('${jsonEncode(results)}\n');
    }
  });
}
