// Isolate the affine fill before any clipping, layers, or background draw.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const int extent = 192;
const shape = ui.Rect.fromLTWH(-50, -50, 100, 100);

void main() {
  testWidgets('Capture rotated rectangular contours over transparent pixels', (
    WidgetTester tester,
  ) async {
    final directory = Platform.environment['INCULAR_AFFINE_SCAN_CAPTURE'];
    if (directory == null) fail('Set INCULAR_AFFINE_SCAN_CAPTURE');
    await tester.runAsync(() async {
      for (final (name, angle, dx, dy) in [
        ('original', 1.0, 0.0, 0.0),
        ('quarter', 1.0, 0.25, 0.5),
        ('reverse', -1.0, 0.5, 0.25),
        ('shallow', 0.3, 0.75, 0.25),
      ]) {
        for (final path in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)
            ..translate(96 + dx, 96 + dy)
            ..rotate(angle);
          final paint = ui.Paint()..color = const ui.Color(0xffff0000);
          if (path) {
            canvas.drawPath(ui.Path()..addRect(shape), paint);
          } else {
            canvas.drawRect(shape, paint);
          }
          final picture = recorder.endRecording();
          final image = await picture.toImage(extent, extent);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          expect(data.lengthInBytes, extent * extent * 4);
          expect(data.getUint8((96 * extent + 96) * 4 + 3), 255);
          expect(data.getUint8(3), 0);
          File('$directory/flutter.$name.${path ? 'path' : 'rect'}.rgba')
              .writeAsBytesSync(
                data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
              );
          image.dispose();
          picture.dispose();
        }
        expect(
          File('$directory/flutter.$name.path.rgba').readAsBytesSync(),
          orderedEquals(
            File('$directory/flutter.$name.rect.rgba').readAsBytesSync(),
          ),
          reason: 'both draw APIs use the same coverage for $name',
        );
      }
    });
  });
}
