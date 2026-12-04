import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const contours = <List<ui.Offset>>[
  [
    ui.Offset(2, 2),
    ui.Offset(14, 2),
    ui.Offset(14, 14),
    ui.Offset(8, 8),
    ui.Offset(2, 14),
  ],
  [
    ui.Offset(2, 2),
    ui.Offset(14, 2),
    ui.Offset(14, 14),
    ui.Offset(9, 8),
    ui.Offset(2, 14),
  ],
  [
    ui.Offset(2.125, 2.25),
    ui.Offset(14.375, 2.75),
    ui.Offset(13.5, 14.25),
    ui.Offset(7.625, 8.125),
    ui.Offset(1.625, 13.875),
  ],
  [
    ui.Offset(2, 2),
    ui.Offset(14, 2),
    ui.Offset(14, 6),
    ui.Offset(6, 6),
    ui.Offset(6, 14),
    ui.Offset(2, 14),
  ],
  [
    ui.Offset(6.082298278809, 2.021497488022),
    ui.Offset(15.778502464294, 5.782298088074),
    ui.Offset(12.017702102661, 15.478502273560),
    ui.Offset(9.050000190735, 8.750000000000),
    ui.Offset(2.321497440338, 11.717701911926),
  ],
];

void main() {
  testWidgets('Separate direct and isolated concave coverage', (tester) async {
    final d = Platform.environment['INCULAR_CONCAVE_PHASE_OUTPUT']!;
    await tester.runAsync(() async {
      final data = StringBuffer();
      for (var i = 0; i < contours.length; i++) {
        final c = contours[i];
        data.writeln(c.map((p) => '${p.dx} ${p.dy}').join(' '));
        final path = ui.Path()..addPolygon(c, true);
        for (final style in ['fill', 'clip', 'saved']) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          final white = ui.Paint()..color = const ui.Color(0xffffffff);
          if (style == 'fill') {
            canvas.drawPath(path, white);
          } else {
            canvas.clipPath(path);
            if (style == 'saved') canvas.saveLayer(null, ui.Paint());
            canvas.drawPaint(white);
            if (style == 'saved') canvas.restore();
          }
          final picture = recorder.endRecording();
          final image = await picture.toImage(18, 18);
          final bytes = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          File('$d/flutter.$i.$style.alpha').writeAsBytesSync([
            for (var p = 0; p < 324; p++) bytes.getUint8(4 * p + 3),
          ]);
          image.dispose();
          picture.dispose();
        }
      }
      File('$d/cases.txt').writeAsStringSync(data.toString());
    });
  });
}
