import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const side = 16;
const clip = ui.Rect.fromLTWH(2.25, 2.5, 8, 8);

Future<List<int>> capture(ui.BlendMode mode) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..drawPaint(ui.Paint()..color = const ui.Color(0xff000000))
    ..clipRect(clip)
    ..saveLayer(null, ui.Paint()..blendMode = mode)
    ..drawPaint(ui.Paint()..color = const ui.Color(0xffffffff))
    ..restore();
  final picture = recorder.endRecording();
  final image = await picture.toImage(side, side);
  try {
    final bytes = (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
    return List.generate(bytes.lengthInBytes, bytes.getUint8);
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  testWidgets(
    'Source and Clear interpolate with the old destination on a soft clip',
    (tester) async {
      final images = (await tester.runAsync(
        () async => [
          await capture(ui.BlendMode.src),
          await capture(ui.BlendMode.clear),
        ],
      ))!;
      const leftEdge = (6 * side + 2) * 4;
      const middle = (6 * side + 6) * 4;
      expect(images[0].sublist(0, 4), [0, 0, 0, 255]);
      expect(images[1].sublist(0, 4), [0, 0, 0, 255]);
      expect(images[0].sublist(middle, middle + 4), [255, 255, 255, 255]);
      expect(images[1].sublist(middle, middle + 4), [0, 0, 0, 0]);
      expect(images[0][leftEdge], inExclusiveRange(0, 255));
      expect(images[1][leftEdge + 3], inExclusiveRange(0, 255));
      final output = Platform.environment['INCULAR_RECT_CLIP_BLEND_OUTPUT'];
      if (output != null)
        File(output).writeAsBytesSync(images.expand((x) => x).toList());
    },
  );
}
