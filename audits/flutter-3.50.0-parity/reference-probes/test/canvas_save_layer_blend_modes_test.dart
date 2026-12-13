import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Canvas restore mode determines where transparent source matters',
    (tester) async {
      final destination =
          Platform.environment['INCULAR_CANVAS_SAVE_LAYER_OUTPUT']!;
      await tester.runAsync(() async {
        const full = ui.Rect.fromLTWH(0, 0, 16, 16);
        const clip = ui.Rect.fromLTWH(2, 2, 12, 12);
        const hint = ui.Rect.fromLTWH(6, 6, 4, 4);
        const mark = ui.Rect.fromLTWH(4, 4, 4, 4);
        const modes = [
          ui.BlendMode.clear,
          ui.BlendMode.dst,
          ui.BlendMode.srcIn,
          ui.BlendMode.dstIn,
          ui.BlendMode.srcOut,
          ui.BlendMode.dstATop,
          ui.BlendMode.modulate,
          ui.BlendMode.multiply,
          ui.BlendMode.dstOut,
          ui.BlendMode.plus,
          ui.BlendMode.srcATop,
          ui.BlendMode.screen,
        ];
        final bytes = <int>[];
        for (final mode in modes) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          canvas.drawRect(full, ui.Paint()..color = const ui.Color(0xff0000ff));
          canvas.clipRect(clip, doAntiAlias: false);
          canvas.saveLayer(hint, ui.Paint()..blendMode = mode);
          canvas.drawRect(mark, ui.Paint()..color = const ui.Color(0xffff0000));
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
        File('$destination/blend-modes.rgba').writeAsBytesSync(bytes);
      });
    },
  );
}
