import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Hard affine oval clips have continuous binary spans', (
    tester,
  ) async {
    const edge = 128;
    final frames = <Object>[];
    await tester.runAsync(() async {
      for (final (name, w, h, affine, parent)
          in <(String, double, double, List<double>, ui.Rect?)>[
            (
              'rotated_circle',
              60,
              60,
              [0.5403023, 0.841471, -0.841471, 0.5403023, 71.25, 18.5],
              null,
            ),
            (
              'rotated_ellipse',
              56,
              32,
              [0.9238795, -0.38268343, 0.38268343, 0.9238795, 23.75, 60.25],
              null,
            ),
            ('shear', 58, 43, [1, 0.28, 0.36, 0.9, 18.25, 12.75], null),
            (
              'reflected_shear',
              46,
              55,
              [0.72, -0.41, -0.33, -0.81, 48.5, 92.25],
              null,
            ),
            ('short', 15, 19, [0.8, 0.6, -0.6, 0.8, 72.5, 20.25], null),
            (
              'left_cut',
              60,
              60,
              [0.5403023, 0.841471, -0.841471, 0.5403023, 27.5, 18.5],
              null,
            ),
            (
              'bottom_cut',
              60,
              60,
              [0.5403023, 0.841471, -0.841471, 0.5403023, 60.25, 82.5],
              null,
            ),
            (
              'top_and_right_cut',
              56,
              32,
              [0.9238795, -0.38268343, 0.38268343, 0.9238795, 100.75, 4.25],
              null,
            ),
            (
              'reflected_parent_cut',
              46,
              55,
              [0.72, -0.41, -0.33, -0.81, 48.5, 92.25],
              const ui.Rect.fromLTRB(38, 52, 72, 73),
            ),
            (
              'sheared_parent_cut',
              58,
              43,
              [1, 0.28, 0.36, 0.9, 18.25, 12.75],
              const ui.Rect.fromLTRB(30, 22, 64, 62),
            ),
          ]) {
        final [a, b, c, d, tx, ty] = affine;
        final rect = ui.Rect.fromLTWH(0, 0, w, h);
        for (final rounded in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          if (parent != null) canvas.clipRect(parent, doAntiAlias: false);
          canvas.transform(
            Float64List.fromList([
              a,
              b,
              0,
              0,
              c,
              d,
              0,
              0,
              0,
              0,
              1,
              0,
              tx,
              ty,
              0,
              1,
            ]),
          );
          if (rounded) {
            canvas.clipRRect(
              ui.RRect.fromRectXY(rect, w / 2, h / 2),
              doAntiAlias: false,
            );
          } else {
            canvas.clipPath(ui.Path()..addOval(rect), doAntiAlias: false);
          }
          canvas.drawPaint(ui.Paint()..color = const ui.Color(0xff00ff00));
          final picture = recorder.endRecording();
          final image = await picture.toImage(edge, edge);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          image.dispose();
          picture.dispose();
          final rows = <List<int>>[];
          for (var y = 0; y < edge; y++) {
            var first = -1;
            var last = -1;
            for (var x = 0; x < edge; x++) {
              final alpha = data.getUint8((y * edge + x) * 4 + 3);
              if (alpha == 0) {
                continue;
              }
              expect(alpha, 255, reason: '$name ($x,$y)');
              if (first == -1) {
                first = x;
              } else {
                expect(x, last + 1);
              }
              last = x;
            }
            if (first != -1) rows.add([y, first, last + 1]);
          }
          expect(rows, isNotEmpty);
          frames.add({
            'name': name,
            'consumer': rounded ? 'rrect' : 'path',
            'size': [w, h],
            'affine': affine,
            if (parent != null)
              'parent': [parent.left, parent.top, parent.right, parent.bottom],
            'rows': rows,
          });
        }
      }
    });
    final output = Platform.environment['INCULAR_HARD_OVAL_SCAN_OUTPUT'];
    if (output != null)
      File(output).writeAsStringSync('${jsonEncode(frames)}\n');
  });
}
