import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Canvas layer filters see transparent pixels and paint alpha', (
    tester,
  ) async {
    final destination =
        Platform.environment['INCULAR_CANVAS_SAVE_LAYER_OUTPUT']!;
    await tester.runAsync(() async {
      const full = ui.Rect.fromLTWH(0, 0, 16, 16);
      const clip = ui.Rect.fromLTWH(2, 2, 12, 12);
      const hint = ui.Rect.fromLTWH(4, 4, 8, 8);
      const mark = ui.Rect.fromLTWH(6, 6, 3, 3);
      final bytes = <int>[];
      for (var i = 0; i < 5; i++) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        canvas.drawRect(full, ui.Paint()..color = const ui.Color(0xff0000ff));
        canvas.clipRect(clip, doAntiAlias: false);
        final paint = ui.Paint()
          ..color = ui.Color(i == 4 ? 0x00000000 : 0x80000000)
          ..colorFilter = ui.ColorFilter.mode(
            const ui.Color(0xff00ff00),
            i == 0 ? ui.BlendMode.srcIn : ui.BlendMode.src,
          );
        canvas.saveLayer(i == 1 || i == 2 ? hint : null, paint);
        if (i != 2 && i != 3) {
          canvas.drawRect(mark, ui.Paint()..color = const ui.Color(0xffff0000));
        }
        canvas.restore();
        final picture = recorder.endRecording();
        final image = await picture.toImage(16, 16);
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        final pixels = data.buffer.asUint8List(
          data.offsetInBytes,
          data.lengthInBytes,
        );
        List<int> pixel(int x, int y) {
          final start = (y * 16 + x) * 4;
          return pixels.sublist(start, start + 4);
        }

        expect(pixel(1, 1), [0, 0, 255, 255]);
        expect(pixel(3, 3), i == 0 ? [0, 0, 255, 255] : [0, 255, 0, 255]);
        expect(pixel(6, 6), i == 0 ? [0, 128, 127, 255] : [0, 255, 0, 255]);
        expect(pixel(14, 14), [0, 0, 255, 255]);
        bytes.addAll(pixels);
        image.dispose();
        picture.dispose();
      }
      File('$destination/filtered-layers.rgba').writeAsBytesSync(bytes);
    });
  });
}
