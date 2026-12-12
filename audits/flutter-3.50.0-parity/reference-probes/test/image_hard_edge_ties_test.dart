import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Axis-aligned hard images round coverage without moving the sampler',
    (tester) async {
      for (final vertical in [false, true]) {
        final sourceRecorder = ui.PictureRecorder();
        final sourceCanvas = ui.Canvas(sourceRecorder);
        sourceCanvas.drawRect(
          const ui.Rect.fromLTWH(0, 0, 1, 1),
          ui.Paint()..color = const ui.Color(0xffff0000),
        );
        sourceCanvas.drawRect(
          vertical
              ? const ui.Rect.fromLTWH(0, 1, 1, 1)
              : const ui.Rect.fromLTWH(1, 0, 1, 1),
          ui.Paint()..color = const ui.Color(0xff0000ff),
        );
        final sourcePicture = sourceRecorder.endRecording();
        final source = (await tester.runAsync(
          () => sourcePicture.toImage(vertical ? 1 : 2, vertical ? 2 : 1),
        ))!;
        sourcePicture.dispose();
        addTearDown(source.dispose);
        for (final shift in [0.25, 0.5, 0.75]) {
          for (final filtering in [
            ui.FilterQuality.none,
            ui.FilterQuality.low,
          ]) {
            final recorder = ui.PictureRecorder();
            final canvas = ui.Canvas(recorder)
              ..translate(vertical ? 0 : shift, vertical ? shift : 0);
            paintImage(
              canvas: canvas,
              rect: vertical
                  ? const ui.Rect.fromLTWH(1, 2, 1, 2)
                  : const ui.Rect.fromLTWH(2, 1, 2, 1),
              image: source,
              fit: BoxFit.fill,
              filterQuality: filtering,
              isAntiAlias: false,
            );
            final picture = recorder.endRecording();
            final image = (await tester.runAsync(() => picture.toImage(8, 8)))!;
            picture.dispose();
            final pixels = (await tester.runAsync(
              () =>
                  image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
            ))!;
            image.dispose();
            final row = [
              for (final x in [1, 2, 3, 4, 5])
                [
                  for (var c = 0; c < 4; c++)
                    pixels.getUint8((vertical ? x * 8 + 1 : 8 + x) * 4 + c),
                ],
            ];
            const clear = [0, 0, 0, 0];
            const red = [255, 0, 0, 255];
            const blue = [0, 0, 255, 255];
            final expected = switch ((shift, filtering)) {
              (0.25, ui.FilterQuality.none) => [clear, red, blue, clear, clear],
              (0.25, ui.FilterQuality.low) => [
                clear,
                red,
                [64, 0, 191, 255],
                clear,
                clear,
              ],
              (0.5, ui.FilterQuality.low) => [
                clear,
                clear,
                [128, 0, 128, 255],
                blue,
                clear,
              ],
              (0.75, ui.FilterQuality.low) => [
                clear,
                clear,
                [191, 0, 64, 255],
                blue,
                clear,
              ],
              _ => [clear, clear, red, blue, clear],
            };
            expect(
              row,
              expected,
              reason: '${filtering.name} at $shift, vertical=$vertical',
            );
          }
        }
      }
    },
  );
}
