import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Partially visible hard oval clips expose exact binary scanline coverage',
    (tester) async {
      const width = 100;
      const height = 80;
      final results = <Object>[];
      await tester.runAsync(() async {
        const viewport = ui.Rect.fromLTWH(0, 0, 100, 80);
        for (final (name, rect, parent) in [
          ('left', const ui.Rect.fromLTWH(-8.25, 5.5, 60, 60), viewport),
          ('top', const ui.Rect.fromLTWH(20, -9.5, 60, 60), viewport),
          ('right', const ui.Rect.fromLTWH(64.25, 4.5, 55, 35), viewport),
          ('bottom', const ui.Rect.fromLTWH(22.5, 54.25, 55, 35), viewport),
          ('near', const ui.Rect.fromLTWH(20, -0.25, 60, 60), viewport),
          (
            'nested',
            const ui.Rect.fromLTWH(20.25, 0.5, 60, 60),
            const ui.Rect.fromLTWH(31, 5, 39, 42),
          ),
          ('outside', const ui.Rect.fromLTWH(101, 0, 12, 12), viewport),
        ]) {
          for (final roundedRect in [false, true]) {
            List<List<int>>? original;
            for (final (sx, sy) in [
              (1.0, 1.0),
              (-1.0, 1.0),
              (1.0, -1.0),
              (-1.0, -1.0),
            ]) {
              final recorder = ui.PictureRecorder();
              final canvas = ui.Canvas(recorder);
              canvas.clipRect(parent, doAntiAlias: false);
              canvas.translate(
                sx < 0 ? width.toDouble() : 0,
                sy < 0 ? height.toDouble() : 0,
              );
              canvas.scale(sx, sy);
              final local = ui.Rect.fromLTWH(
                sx < 0 ? width - rect.right : rect.left,
                sy < 0 ? height - rect.bottom : rect.top,
                rect.width,
                rect.height,
              );
              if (roundedRect) {
                canvas.clipRRect(
                  ui.RRect.fromRectXY(local, rect.width / 2, rect.height / 2),
                  doAntiAlias: false,
                );
              } else {
                canvas.clipPath(ui.Path()..addOval(local), doAntiAlias: false);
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
              if (name == 'outside') {
                expect(rows, isEmpty);
              } else {
                expect(rows, isNotEmpty);
                expect(
                  rows.every(
                    (row) =>
                        row[0] >= parent.top &&
                        row[0] < parent.bottom &&
                        row[1] >= parent.left &&
                        row[2] <= parent.right,
                  ),
                  isTrue,
                );
              }
              if (sx == 1 && sy == 1) {
                original = rows;
              } else {
                expect(
                  rows,
                  original,
                  reason: '$name, rrect: $roundedRect, axes: ($sx,$sy)',
                );
                continue;
              }
              results.add({
                'name': name,
                'consumer': roundedRect ? 'rrect' : 'path',
                'rect': [rect.left, rect.top, rect.width, rect.height],
                'parent': [
                  parent.left,
                  parent.top,
                  parent.width,
                  parent.height,
                ],
                'rows': rows,
              });
            }
          }
        }
      });
      final output = Platform.environment['INCULAR_HARD_OVAL_SCAN_OUTPUT'];
      if (output != null) {
        File(output).writeAsStringSync('${jsonEncode(results)}\n');
      }
    },
  );
}
