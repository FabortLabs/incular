import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<ui.Image> source(List<int> pixels) {
  final Completer<ui.Image> result = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    Uint8List.fromList(pixels),
    4,
    1,
    ui.PixelFormat.rgba8888,
    result.complete,
  );
  return result.future;
}

Future<List<List<int>>> samples(
  ui.Image image,
  ui.FilterQuality quality,
) async {
  final ui.PictureRecorder recorder = ui.PictureRecorder();
  final ui.Canvas canvas = ui.Canvas(recorder);
  canvas.drawImageRect(
    image,
    const ui.Rect.fromLTWH(0, 0, 4, 1),
    const ui.Rect.fromLTWH(0, 0, 12, 3),
    ui.Paint()..filterQuality = quality,
  );
  final ui.Picture picture = recorder.endRecording();
  final ui.Image frame = picture.toImageSync(12, 3);
  final ByteData data = (await frame.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!;
  final Uint8List bytes = data.buffer.asUint8List(
    data.offsetInBytes,
    data.lengthInBytes,
  );
  final List<List<int>> row = List<List<int>>.generate(12, (int x) {
    final int offset = (12 + x) * 4;
    return bytes.sublist(offset, offset + 4);
  });
  frame.dispose();
  picture.dispose();
  return row;
}

void main() {
  test(
    'raw magnification distinguishes linear and cubic image filtering',
    () async {
      final ui.Image image = await source(<int>[
        0,
        0,
        0,
        255,
        64,
        0,
        0,
        255,
        240,
        0,
        0,
        255,
        255,
        0,
        0,
        255,
      ]);
      addTearDown(image.dispose);
      final List<List<int>> low = await samples(image, ui.FilterQuality.low);
      final List<List<int>> high = await samples(image, ui.FilterQuality.high);
      expect(low.map((List<int> pixel) => pixel[0]), <int>[
        0,
        0,
        21,
        43,
        64,
        123,
        181,
        240,
        245,
        250,
        255,
        255,
      ]);
      expect(high.map((List<int> pixel) => pixel[0]), <int>[
        0,
        4,
        17,
        38,
        70,
        123,
        184,
        231,
        251,
        254,
        254,
        255,
      ]);
      for (final List<int> pixel in <List<int>>[...low, ...high]) {
        expect(pixel.sublist(1), <int>[0, 0, 255]);
      }
    },
  );
}
