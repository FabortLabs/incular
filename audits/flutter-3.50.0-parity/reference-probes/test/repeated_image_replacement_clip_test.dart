import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A repeated transparent source replaces only its fitted clipped footprint',
    (tester) async {
      final sourceRecorder = ui.PictureRecorder();
      ui.Canvas(sourceRecorder).drawColor(const ui.Color(0), ui.BlendMode.src);
      final sourcePicture = sourceRecorder.endRecording();
      final source = (await tester.runAsync(
        () => sourcePicture.toImage(10, 10),
      ))!;
      sourcePicture.dispose();
      addTearDown(source.dispose);
      const red = ui.Color(0xffff0000);
      for (final flip in [false, true]) {
        final rec = ui.PictureRecorder();
        final canvas = ui.Canvas(rec)..drawColor(red, ui.BlendMode.src);
        paintImage(
          canvas: canvas,
          rect: const ui.Rect.fromLTWH(10, 10, 40, 20),
          image: source,
          fit: BoxFit.scaleDown,
          repeat: ImageRepeat.repeatX,
          flipHorizontally: flip,
          blendMode: ui.BlendMode.src,
        );
        final picture = rec.endRecording();
        final image = (await tester.runAsync(() => picture.toImage(60, 40)))!;
        picture.dispose();
        final bytes = (await tester.runAsync(
          () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
        ))!;
        image.dispose();
        for (var y = 0; y < 40; y++) {
          for (var x = 0; x < 60; x++) {
            final inside = x >= 10 && x < 50 && y >= 15 && y < 25;
            final at = (y * 60 + x) * 4;
            final actual = [for (var i = 0; i < 4; i++) bytes.getUint8(at + i)];
            expect(
              actual,
              inside ? [0, 0, 0, 0] : [255, 0, 0, 255],
              reason: 'pixel ($x,$y), flip=$flip',
            );
          }
        }
      }
    },
  );
}
