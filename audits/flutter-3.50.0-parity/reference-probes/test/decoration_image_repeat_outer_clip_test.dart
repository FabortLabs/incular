import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Repeated image clipping at a half-pixel boundary', (
    tester,
  ) async {
    final sourceRecorder = ui.PictureRecorder();
    ui.Canvas(sourceRecorder)
        .drawColor(const ui.Color(0xff0000ff), ui.BlendMode.src);
    final sourcePicture = sourceRecorder.endRecording();
    final source = (await tester.runAsync(() => sourcePicture.toImage(8, 8)))!;
    sourcePicture.dispose();
    addTearDown(source.dispose);

    for (final aa in [false, true]) {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder)..translate(0.5, 0);
      paintImage(
        canvas: canvas,
        rect: const ui.Rect.fromLTWH(8, 8, 40, 8),
        image: source,
        fit: BoxFit.none,
        alignment: Alignment.centerLeft,
        repeat: ImageRepeat.repeatX,
        filterQuality: ui.FilterQuality.none,
        isAntiAlias: aa,
        colorFilter: const ui.ColorFilter.mode(
          ui.Color(0x8000ff00),
          ui.BlendMode.src,
        ),
      );
      final picture = recorder.endRecording();
      final image = (await tester.runAsync(() => picture.toImage(60, 24)))!;
      picture.dispose();
      final pixels = (await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      image.dispose();
      final row = [
        for (final x in [7, 8, 9, 16, 47, 48, 49])
          [for (var c = 0; c < 4; c++) pixels.getUint8((11 * 60 + x) * 4 + c)],
      ];
      final expected = aa
          ? [0, 32, 128, 112, 128, 32, 0]
          : [0, 0, 128, 128, 128, 64, 0];
      expect(row, [
        for (final alpha in expected)
          if (alpha == 0) [0, 0, 0, 0] else [0, 255, 0, alpha],
      ]);
    }
  });
}
