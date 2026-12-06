import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Read difference clips including restores and a rotated hole', (
    tester,
  ) async {
    final dir = Platform.environment['INCULAR_CLIP_DIFFERENCE_OUTPUT']!;
    await tester.runAsync(() async {
      const white = ui.Color(0xffffffff);
      const red = ui.Color(0xffff0000);
      const blue = ui.Color(0xff0000ff);
      final bytes = <int>[];
      for (var i = 0; i < 12; i++) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        if (i == 4 || i == 5) {
          canvas.clipRect(const ui.Rect.fromLTRB(1, 1, 15, 15));
        }
        canvas.save();
        if (i == 3 || i == 7) {
          canvas.translate(8, 8);
          canvas.rotate(.37);
        }
        canvas.clipRect(
          switch (i) {
            0 => const ui.Rect.fromLTRB(4, 4, 12, 12),
            3 || 7 => const ui.Rect.fromLTRB(-4, -3, 4, 3),
            6 => const ui.Rect.fromLTRB(20, 20, 24, 25),
            8 => const ui.Rect.fromLTRB(-1, -1, 17, 17),
            9 => const ui.Rect.fromLTRB(4, 4, 4, 12),
            10 => const ui.Rect.fromLTRB(-1.5, -1.25, 11.5, 11.5),
            11 => const ui.Rect.fromLTRB(4.09375, 4.09375, 11.09375, 11.09375),
            _ => const ui.Rect.fromLTRB(4.25, 4.75, 11.75, 11.25),
          },
          clipOp: ui.ClipOp.difference,
          doAntiAlias: i != 1 && i != 7,
        );
        if (i == 5) {
          canvas.clipRect(
            const ui.Rect.fromLTRB(7.125, 6.25, 14.5, 12.75),
            clipOp: ui.ClipOp.difference,
          );
        }
        if (i == 2) canvas.drawPaint(ui.Paint()..color = red);
        canvas.drawPaint(ui.Paint()..color = white);
        canvas.restore();
        if (i == 4) {
          canvas.drawRect(
            const ui.Rect.fromLTWH(6, 6, 2, 2),
            ui.Paint()..color = blue,
          );
        }
        final picture = recorder.endRecording();
        final image = await picture.toImage(16, 16);
        final rgba = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        bytes.addAll(
          rgba.buffer.asUint8List(rgba.offsetInBytes, rgba.lengthInBytes),
        );
        image.dispose();
        picture.dispose();
      }
      File('$dir/difference.rgba').writeAsBytesSync(bytes);
    });
  });
}
