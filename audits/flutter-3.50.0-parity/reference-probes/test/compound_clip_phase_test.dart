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

const overlaps = <(List<ui.Offset>, List<ui.Offset>)>[
  (
    [
      ui.Offset(2.25, 2.1),
      ui.Offset(14.1, 3.75),
      ui.Offset(13.2, 14.2),
      ui.Offset(2.8, 13.75),
    ],
    [ui.Offset(8.35, 1.4), ui.Offset(15.3, 9.05), ui.Offset(5.85, 10.1)],
  ),
  (
    [
      ui.Offset(2.125, 2.25),
      ui.Offset(11.375, 3.875),
      ui.Offset(9.125, 12.25),
      ui.Offset(1.75, 8.625),
    ],
    [
      ui.Offset(6.375, 6.25),
      ui.Offset(15.125, 7.125),
      ui.Offset(14.125, 14.375),
      ui.Offset(5.375, 13.25),
    ],
  ),
  (
    [
      ui.Offset(2, 2),
      ui.Offset(14, 2),
      ui.Offset(14, 14),
      ui.Offset(9, 8),
      ui.Offset(2, 14),
    ],
    [ui.Offset(8, 7.25), ui.Offset(13, 10.125), ui.Offset(8.625, 15.25)],
  ),
  (
    [
      ui.Offset(1.109375, 5.890625),
      ui.Offset(6.96875, 1.484375),
      ui.Offset(10.734375, 8.546875),
      ui.Offset(8.515625, 7.953125),
      ui.Offset(6.25, 12.609375),
    ],
    [
      ui.Offset(6.78125, 8.421875),
      ui.Offset(14.203125, 6.0),
      ui.Offset(14.0, 13.0),
    ],
  ),
];

void main() {
  testWidgets('Read pinned compound polygon clips', (tester) async {
    await record(tester, inputs, 'phases.alpha');
  });
  testWidgets('Read pinned overlapping polygon clips', (tester) async {
    await record(tester, overlaps, 'overlap.alpha');
  });
}

Future<void> record(
  WidgetTester tester,
  List<(List<ui.Offset>, List<ui.Offset>)> polygons,
  String name,
) async {
  final d = Platform.environment['INCULAR_CONCAVE_PHASE_OUTPUT']!;
  await tester.runAsync(() async {
    final masks = <int>[];
    for (var i = 0; i < polygons.length; i++) {
      final (first, second) = polygons[i];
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
    File('$d/$name').writeAsBytesSync(masks);
  });
}
