import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('oversized image highlight inverts and flips the actual pixels', (
    tester,
  ) async {
    final originalError = FlutterError.onError;
    final warnings = <String>[];
    FlutterError.onError = (error) => warnings.add(error.exceptionAsString());
    addTearDown(() {
      debugInvertOversizedImages = false;
      FlutterError.onError = originalError;
    });

    const topColor = ui.Color(0xffc81428);
    const bottomColor = ui.Color(0xff1432b4);
    final source = ui.PictureRecorder();
    final sourceCanvas = ui.Canvas(source);
    sourceCanvas.drawRect(
      const ui.Rect.fromLTWH(0, 0, 300, 150),
      ui.Paint()..color = topColor,
    );
    sourceCanvas.drawRect(
      const ui.Rect.fromLTWH(0, 150, 300, 150),
      ui.Paint()..color = bottomColor,
    );
    final picture = source.endRecording();
    final bitmap = picture.toImageSync(300, 300);
    addTearDown(bitmap.dispose);
    addTearDown(picture.dispose);

    await tester.runAsync(() async {
      for (final enabled in [false, true, false]) {
        debugInvertOversizedImages = enabled;
        final recorder = ui.PictureRecorder();
        paintImage(
          canvas: ui.Canvas(recorder),
          rect: const ui.Rect.fromLTWH(0, 0, 100, 50),
          image: bitmap,
          fit: BoxFit.fill,
          debugImageLabel: 'asymmetric test bitmap',
          filterQuality: ui.FilterQuality.none,
        );
        final picture = recorder.endRecording();
        final frame = await picture.toImage(100, 50);
        try {
          final pixels = (await frame.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          expect(
            pixels.getUint32(4 * (5 * 100 + 50)),
            enabled ? 0xebcd4bff : 0xc81428ff,
          );
          expect(
            pixels.getUint32(4 * (45 * 100 + 50)),
            enabled ? 0x37ebd7ff : 0x1432b4ff,
          );
        } finally {
          frame.dispose();
          picture.dispose();
        }
      }
    });
    expect(warnings, hasLength(1));
  });
}
