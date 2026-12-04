// Isolate a straight stroke before any image filter or path intersection.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const int width = 128;
const int height = 104;

Future<void> capture(
  String directory,
  String name,
  void Function(ui.Canvas, ui.Paint) draw,
) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  draw(canvas, ui.Paint()..color = const ui.Color(0xff455a64));
  final picture = recorder.endRecording();
  try {
    final image = await picture.toImage(width, height);
    try {
      final data = (await image.toByteData(
        format: ui.ImageByteFormat.rawStraightRgba,
      ))!;
      expect(data.lengthInBytes, width * height * 4);
      File('$directory/$name.rgba').writeAsBytesSync(
        data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
      );
    } finally {
      image.dispose();
    }
  } finally {
    picture.dispose();
  }
}

void main() {
  testWidgets('Diagonal path stroke, reversed stroke, line, and outline', (
    WidgetTester tester,
  ) async {
    final directory = Platform.environment['INCULAR_DIAGONAL_STROKE_DIR'];
    if (directory == null) fail("Set INCULAR_DIAGONAL_STROKE_DIR");
    await tester.runAsync(() async {
      for (final phase in <double>[0, 0.25, 0.5, 0.75]) {
        final start = ui.Offset(16 + phase, 16 + phase);
        final end = ui.Offset(112 + phase, 88 + phase);
        final delta = end - start;
        final normal = ui.Offset(-delta.dy, delta.dx) / delta.distance;
        final prefix = phase.toString();
        await capture(directory, '${prefix}_stroke', (canvas, paint) {
          paint
            ..style = ui.PaintingStyle.stroke
            ..strokeWidth = 2;
          canvas.drawPath(ui.Path()..addPolygon([start, end], false), paint);
        });
        await capture(directory, '${prefix}_reversed', (canvas, paint) {
          paint
            ..style = ui.PaintingStyle.stroke
            ..strokeWidth = 2;
          canvas.drawPath(ui.Path()..addPolygon([end, start], false), paint);
        });
        await capture(directory, '${prefix}_line', (canvas, paint) {
          paint.strokeWidth = 2;
          canvas.drawLine(start, end, paint);
        });
        await capture(directory, '${prefix}_outline', (canvas, paint) {
          canvas.drawPath(
            ui.Path()..addPolygon([
              start + normal,
              end + normal,
              end - normal,
              start - normal,
            ], true),
            paint,
          );
        });
      }
    });
  });
}
