// Separate surface and child coverage from compositing on a white backdrop.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const int extent = 192;
const red = ui.Color(0xffff0000);
const white = ui.Color(0xffffffff);
const square = ui.Rect.fromLTWH(-50, -50, 100, 100);
const points = <ui.Offset>[
  ui.Offset(-30, -50),
  ui.Offset(30, -50),
  ui.Offset(50, -30),
  ui.Offset(50, 30),
  ui.Offset(30, 50),
  ui.Offset(-30, 50),
  ui.Offset(-50, 30),
  ui.Offset(-50, -30),
];

void main() {
  testWidgets('Isolate rotated bevel surface and child coverage', (
    tester,
  ) async {
    final directory = Platform.environment['INCULAR_BEVEL_COMPONENT_CAPTURE'];
    if (directory == null) fail('Set INCULAR_BEVEL_COMPONENT_CAPTURE');
    await tester.runAsync(() async {
      final bevel = ui.Path()..addPolygon(points, true);
      for (final mode in ['none', 'hard', 'aa', 'saved']) {
        for (final component in ['surface', 'child', 'stack']) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          if (component == 'stack') canvas.drawColor(white, ui.BlendMode.src);
          canvas.translate(96, 96);
          canvas.rotate(1);
          final surface = component != 'child';
          final child = component != 'surface';
          final paint = ui.Paint();
          if (surface && mode != 'saved') {
            canvas.drawPath(bevel, paint..color = red);
          }
          if (mode != 'none') {
            canvas.clipPath(bevel, doAntiAlias: mode != 'hard');
          }
          if (mode == 'saved') {
            canvas.saveLayer(square, ui.Paint());
            if (surface) canvas.drawPaint(paint..color = red);
          }
          if (child) canvas.drawRect(square, paint..color = white);
          if (mode == 'saved') canvas.restore();
          final picture = recorder.endRecording();
          final image = await picture.toImage(extent, extent);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          expect(data.lengthInBytes, extent * extent * 4);
          expect(
            data.getUint32(4 * (96 * extent + 96)),
            child ? 0xffffffff : 0xff0000ff,
          );
          expect(data.getUint32(0), component == 'stack' ? 0xffffffff : 0);
          File('$directory/flutter.$mode.$component.rgba').writeAsBytesSync(
            data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
          );
          image.dispose();
          picture.dispose();
        }
      }
    });
  });
}
