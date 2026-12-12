import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const palette = [
  0xffff0000,
  0xff00ff00,
  0xff0000ff,
  0xffffff00,
  0xffff00ff,
  0xff00ffff,
  0xff205080,
  0xffa04020,
  0xff60a020,
];

Future<ui.Image> sourceImage() async {
  final bytes = Uint8List.fromList([
    for (var y = 0; y < 5; y++)
      for (var x = 0; x < 5; x++)
        ...rgba(
          palette[(y < 2 ? 0 : (y < 4 ? 1 : 2)) * 3 +
              (x < 1 ? 0 : (x < 3 ? 1 : 2))],
        ),
  ]);
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  final descriptor = ui.ImageDescriptor.raw(
    buffer,
    width: 5,
    height: 5,
    pixelFormat: ui.PixelFormat.rgba8888,
  );
  final codec = await descriptor.instantiateCodec();
  try {
    return (await codec.getNextFrame()).image;
  } finally {
    codec.dispose();
    descriptor.dispose();
    buffer.dispose();
  }
}

List<int> rgba(int color) => [
  (color >> 16) & 255,
  (color >> 8) & 255,
  color & 255,
  color >> 24,
];

void main() {
  testWidgets('Read pinned Canvas image regions and nine slices', (
    tester,
  ) async {
    final dir = Platform.environment['INCULAR_CANVAS_REGIONS_OUTPUT']!;
    await tester.runAsync(() async {
      final source = await sourceImage();
      final full = ui.Rect.fromLTWH(0, 0, 5, 5);
      const target = ui.Rect.fromLTWH(2, 2, 12, 8);
      const center = ui.Rect.fromLTRB(1, 2, 3, 4);
      final paint = ui.Paint();
      final half = ui.Paint()..color = const ui.Color(0x80ff1200);
      final linear = ui.Paint()..filterQuality = ui.FilterQuality.low;
      final tint = ui.Paint()
        ..color = const ui.Color(0x80ffffff)
        ..colorFilter = const ui.ColorFilter.mode(
          ui.Color(0xff00ff00),
          ui.BlendMode.srcIn,
        );
      final draws = <void Function(ui.Canvas)>[
        (canvas) => canvas.drawImage(source, const ui.Offset(3, 2), paint),
        (canvas) => canvas.drawImageRect(
          source,
          const ui.Rect.fromLTWH(-2, 1, 4, 4),
          target,
          paint,
        ),
        (canvas) => canvas.drawImageRect(
          source,
          const ui.Rect.fromLTWH(5, 5, 3, 3),
          target,
          paint,
        ),
        (canvas) => canvas.drawImageNine(source, center, target, paint),
        (canvas) => canvas.drawImageNine(
          source,
          center,
          const ui.Rect.fromLTWH(2, 2, 2, 2),
          paint,
        ),
        (canvas) => canvas.drawImageNine(
          source,
          const ui.Rect.fromLTRB(.6, 1.6, 3.4, 3.6),
          target,
          paint,
        ),
        (canvas) => canvas.drawImageNine(
          source,
          const ui.Rect.fromLTRB(-1, 2, 3, 4),
          target,
          paint,
        ),
        (canvas) => canvas.drawImageRect(source, full, target, half),
        (canvas) =>
            canvas.drawImage(source, const ui.Offset(3.25, 2.75), paint),
        (canvas) => canvas.drawImageRect(
          source,
          const ui.Rect.fromLTWH(1, 0, 2, 2),
          target,
          linear,
        ),
        (canvas) => canvas.drawImageNine(source, center, target, linear),
        (canvas) => canvas.drawImageRect(
          source,
          full,
          const ui.Rect.fromLTWH(2.1, 2.3, 8.6, 5.2),
          paint,
        ),
        (canvas) => canvas.drawImageNine(source, center, target, tint),
        (canvas) => canvas.drawImageNine(
          source,
          const ui.Rect.fromLTRB(2, 2, 2, 4),
          target,
          paint,
        ),
        (canvas) => canvas.drawImageRect(
          source,
          full,
          const ui.Rect.fromLTWH(3.25, 2.75, 5, 5),
          ui.Paint()..isAntiAlias = false,
        ),
      ];
      final frames = <int>[];
      for (final draw in draws) {
        final recorder = ui.PictureRecorder();
        draw(ui.Canvas(recorder));
        final picture = recorder.endRecording();
        final image = await picture.toImage(20, 16);
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        frames.addAll(
          data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
        );
        image.dispose();
        picture.dispose();
      }
      source.dispose();
      File('$dir/regions.rgba').writeAsBytesSync(frames);
    });
  });
}
