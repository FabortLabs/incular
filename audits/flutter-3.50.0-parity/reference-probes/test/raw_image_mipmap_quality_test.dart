import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<List<int>> render(
  ui.Image source,
  int width,
  ui.FilterQuality quality, {
  int height = 1,
  bool transform = false,
}) async {
  final ui.PictureRecorder recording = ui.PictureRecorder();
  final ui.Canvas canvas = ui.Canvas(recording);
  final ui.Rect original = ui.Rect.fromLTWH(
    0,
    0,
    source.width.toDouble(),
    source.height.toDouble(),
  );
  if (transform) {
    canvas.scale(width / source.width, height / source.height);
  }
  canvas.drawImageRect(
    source,
    original,
    transform
        ? original
        : ui.Rect.fromLTWH(0, 0, width.toDouble(), height.toDouble()),
    ui.Paint()..filterQuality = quality,
  );
  final ui.Picture picture = recording.endRecording();
  final ui.Image output = picture.toImageSync(width, height);
  final ByteData pixels = (await output.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  ))!;
  final List<int> red = List<int>.generate(
    width * height,
    (int index) => pixels.getUint8(index * 4),
  );
  output.dispose();
  picture.dispose();
  return red;
}

void main() {
  test(
    'medium filtering selects the retained mip level during minification',
    () async {
      final Completer<ui.Image> ready = Completer<ui.Image>();
      final Uint8List rgba = Uint8List.fromList(
        <int>[
          0,
          255,
          255,
          255,
          0,
          0,
          0,
          255,
        ].expand((int r) => <int>[r, 0, 0, 255]).toList(),
      );
      ui.decodeImageFromPixels(
        rgba,
        8,
        1,
        ui.PixelFormat.rgba8888,
        ready.complete,
      );
      final ui.Image source = await ready.future;
      addTearDown(source.dispose);
      final List<int> low = await render(source, 2, ui.FilterQuality.low);
      final List<int> medium = await render(source, 2, ui.FilterQuality.medium);
      final List<int> nonOctave = await render(
        source,
        3,
        ui.FilterQuality.medium,
      );
      expect(low, <int>[255, 0]);
      expect(medium, <int>[191, 63]);
      expect(nonOctave, <int>[154, 128, 100]);
    },
  );
  test('medium filtering sees the same 4:1 reduction in destination or canvas geometry', () async {
    final Completer<ui.Image> ready = Completer<ui.Image>();
    final Uint8List rgba = Uint8List.fromList(<int>[
      for (int y = 0; y < 32; ++y)
        for (int x = 0; x < 32; ++x)
          ...(x % 4 == 0 ? <int>[255, 255, 255, 255] : <int>[0, 0, 0, 255]),
    ]);
    ui.decodeImageFromPixels(
      rgba,
      32,
      32,
      ui.PixelFormat.rgba8888,
      ready.complete,
    );
    final ui.Image source = await ready.future;
    addTearDown(source.dispose);
    for (final bool transform in <bool>[false, true]) {
      expect(
        await render(
          source,
          8,
          ui.FilterQuality.low,
          height: 8,
          transform: transform,
        ),
        List<int>.filled(64, 0),
      );
      final List<int> actual = await render(
        source,
        8,
        ui.FilterQuality.medium,
        height: 8,
        transform: transform,
      );
      expect(
        actual,
        List<int>.filled(64, 63),
        reason: 'canvasScale=$transform',
      );
    }
  });
}
