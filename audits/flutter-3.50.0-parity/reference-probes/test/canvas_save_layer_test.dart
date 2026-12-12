import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Canvas saveLayer composites at restore', (tester) async {
    final dir = Platform.environment['INCULAR_CANVAS_SAVE_LAYER_OUTPUT']!;
    await tester.runAsync(() async {
      const full = ui.Rect.fromLTWH(0, 0, 16, 16);
      const left = ui.Rect.fromLTWH(2, 2, 8, 8);
      const right = ui.Rect.fromLTWH(6, 5, 8, 8);
      const center = ui.Rect.fromLTWH(4, 4, 8, 8);
      const narrowHint = ui.Rect.fromLTWH(6, 6, 4, 4);
      const red = ui.Color(0xffff0000);
      const green = ui.Color(0xff00ff00);
      const blue = ui.Color(0xff0000ff);
      const white = ui.Color(0xffffffff);
      final bytes = <int>[];
      for (var i = 0; i < 8; i++) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        if (i >= 3) canvas.drawRect(full, ui.Paint()..color = blue);
        if (i == 4 || i == 5 || i == 7) {
          canvas.clipRect(center, doAntiAlias: false);
        }
        final paint = ui.Paint();
        if (i <= 1 || i == 6) {
          paint.color = const ui.Color(0x80000000);
        }
        if (i == 3 || i == 4 || i == 5) {
          paint.blendMode = ui.BlendMode.src;
        }
        if (i == 7) {
          paint.colorFilter = const ui.ColorFilter.mode(
            ui.Color(0x8000ff00),
            ui.BlendMode.srcIn,
          );
        }
        canvas.saveLayer(i == 1 || i == 2 || i == 5 ? narrowHint : null, paint);
        if (i == 6) {
          canvas.saveLayer(
            null,
            ui.Paint()..color = const ui.Color(0x80000000),
          );
        }
        if (i != 4) canvas.drawRect(left, ui.Paint()..color = red);
        if (i <= 2) canvas.drawRect(right, ui.Paint()..color = green);
        if (i == 6) canvas.restore();
        canvas.restore();
        if (i == 1) {
          canvas.drawRect(
            const ui.Rect.fromLTWH(14, 0, 2, 2),
            ui.Paint()..color = white,
          );
        }
        final picture = recorder.endRecording();
        final image = await picture.toImage(16, 16);
        final rgba = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        final pixels = rgba.buffer.asUint8List(
          rgba.offsetInBytes,
          rgba.lengthInBytes,
        );
        List<int> pixel(int x, int y) {
          final start = (y * 16 + x) * 4;
          return pixels.sublist(start, start + 4);
        }

        // Sample the overlap, the edge outside the hint, and pixels that a
        // destination-changing layer must clear even without source paint.
        expect(pixel(7, 7), switch (i) {
          0 || 1 => [0, 255, 0, 128],
          2 => [0, 255, 0, 255],
          4 => [0, 0, 0, 0],
          6 => [64, 0, 191, 255],
          7 => [0, 128, 127, 255],
          _ => [255, 0, 0, 255],
        });
        expect(pixel(5, 5), switch (i) {
          0 => [255, 0, 0, 128],
          1 || 2 || 4 => [0, 0, 0, 0],
          6 => [64, 0, 191, 255],
          7 => [0, 128, 127, 255],
          _ => [255, 0, 0, 255],
        });
        if (i == 4 || i == 5) {
          expect(pixel(11, 11), [0, 0, 0, 0]);
          expect(pixel(12, 12), [0, 0, 255, 255]);
        }
        bytes.addAll(pixels);
        image.dispose();
        picture.dispose();
      }
      File('$dir/save-layer.rgba').writeAsBytesSync(bytes);
    });
  });
}
