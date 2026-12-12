import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Canvas Source layers replace only the previous clip', (
    tester,
  ) async {
    final destination =
        Platform.environment['INCULAR_CANVAS_SAVE_LAYER_OUTPUT']!;
    await tester.runAsync(() async {
      const full = ui.Rect.fromLTWH(0, 0, 16, 16);
      const center = ui.Rect.fromLTWH(4, 4, 8, 8);
      const fractional = ui.Rect.fromLTRB(3.25, 3.25, 12.75, 12.75);
      const hint = ui.Rect.fromLTWH(6, 6, 4, 4);
      const mark = ui.Rect.fromLTWH(2, 2, 8, 8);
      const blue = ui.Color(0xff0000ff);
      const red = ui.Color(0xffff0000);
      final bytes = <int>[];
      for (var i = 0; i < 5; i++) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        canvas.drawRect(full, ui.Paint()..color = blue);
        if (i == 1 || i == 2) {
          canvas.clipRect(fractional);
        } else if (i == 3) {
          canvas.clipRect(fractional, clipOp: ui.ClipOp.difference);
        } else if (i == 4) {
          canvas.clipRect(center, doAntiAlias: false);
        }
        final paint = ui.Paint()..blendMode = ui.BlendMode.src;
        if (i == 4) {
          paint.color = const ui.Color(0x40000000);
          paint.colorFilter = const ui.ColorFilter.mode(
            ui.Color(0xff00ff00),
            ui.BlendMode.srcIn,
          );
        }
        canvas.saveLayer(i >= 3 ? hint : null, paint);
        if (i != 0 && i != 1) {
          canvas.drawRect(mark, ui.Paint()..color = red);
        }
        canvas.restore();
        final picture = recorder.endRecording();
        final image = await picture.toImage(16, 16);
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        bytes.addAll(
          data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
        );
        image.dispose();
        picture.dispose();
      }
      File('$destination/source-layers.rgba').writeAsBytesSync(bytes);
    });
  });
}
