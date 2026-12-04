import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const inputs = <(List<ui.Offset>, List<ui.Offset>)>[
  (
    [
      ui.Offset(2.25, 2.1),
      ui.Offset(14.1, 1.75),
      ui.Offset(15.2, 14.2),
      ui.Offset(2.8, 14.75),
    ],
    [ui.Offset(6.35, 5.4), ui.Offset(11.3, 6.05), ui.Offset(8.85, 11.1)],
  ),
  (
    [
      ui.Offset(2.125, 2.25),
      ui.Offset(6.375, 2.875),
      ui.Offset(6.125, 9.25),
      ui.Offset(1.75, 8.625),
    ],
    [
      ui.Offset(9.375, 6.25),
      ui.Offset(15.125, 7.125),
      ui.Offset(11.875, 14.375),
    ],
  ),
  (
    [
      ui.Offset(4.85, 2.1),
      ui.Offset(14.25, 3.5),
      ui.Offset(12.35, 14.2),
      ui.Offset(2.8, 13.75),
    ],
    [
      ui.Offset(6.5, 5.25),
      ui.Offset(11.625, 6.5),
      ui.Offset(10.5, 10.75),
      ui.Offset(6, 10),
    ],
  ),
];

void main() {
  testWidgets('Read pinned compound polygon clips', (tester) async {
    final d = Platform.environment['INCULAR_CONCAVE_PHASE_OUTPUT']!;
    await tester.runAsync(() async {
      final masks = <int>[];
      for (var i = 0; i < inputs.length; i++) {
        final (first, second) = inputs[i];
        for (final rule in ui.PathFillType.values) {
          for (final reverse in [false, true]) {
            final path = ui.Path()
              ..fillType = rule
              ..addPolygon(first, true)
              ..addPolygon(reverse ? second.reversed.toList() : second, true);
            List<int>? direct;
            for (final isolated in [false, true]) {
              final recorder = ui.PictureRecorder();
              final canvas = ui.Canvas(recorder)..clipPath(path);
              if (isolated) canvas.saveLayer(null, ui.Paint());
              canvas.drawPaint(ui.Paint()..color = const ui.Color(0xffffffff));
              if (isolated) canvas.restore();
              final picture = recorder.endRecording();
              final image = await picture.toImage(18, 18);
              final data = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              final alpha = [
                for (var n = 0; n < 324; n++) data.getUint8(4 * n + 3),
              ];
              if (isolated) {
                expect(
                  alpha,
                  direct,
                  reason: 'case $i ${rule.name}, reversed=$reverse',
                );
              } else {
                masks.addAll(alpha);
                direct = alpha;
              }
              image.dispose();
              picture.dispose();
            }
          }
        }
      }
      File('$d/phases.alpha').writeAsBytesSync(masks);
    });
  });
}
