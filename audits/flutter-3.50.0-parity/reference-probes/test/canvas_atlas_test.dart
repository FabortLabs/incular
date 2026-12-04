import 'dart:io';
import 'dart:math' as math;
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
  testWidgets('Read atlas order, anchors, paint and commensurate raw input', (
    tester,
  ) async {
    final dir = Platform.environment['INCULAR_CANVAS_ATLAS_OUTPUT']!;
    await tester.runAsync(() async {
      final source = await sourceImage();
      final transforms = [
        ui.RSTransform(2, 0, 2, 2),
        ui.RSTransform.fromComponents(
          rotation: math.pi / 2,
          scale: 1,
          anchorX: 1,
          anchorY: 0,
          translateX: 12,
          translateY: 3,
        ),
        ui.RSTransform(.75, .5, 3.25, 3.25),
      ];
      const clips = [
        ui.Rect.fromLTWH(0, 0, 2, 2),
        ui.Rect.fromLTWH(2, 2, 3, 3),
        ui.Rect.fromLTWH(3, 0, 2, 3),
      ];
      const hint = ui.Rect.fromLTRB(0, 0, 20, 16);
      final defaults = ui.Paint();
      final half = ui.Paint()..color = const ui.Color(0x80ffffff);
      final hard = ui.Paint()..isAntiAlias = false;
      const tones = [
        ui.Color(0x8080ff00),
        ui.Color(0xffa00000),
        ui.Color(0xff0000ff),
      ];
      final packedTransforms = Float32List.fromList([
        for (final t in transforms) ...[t.scos, t.ssin, t.tx, t.ty],
      ]);
      final packedClips = Float32List.fromList([
        for (final r in clips) ...[r.left, r.top, r.right, r.bottom],
      ]);
      final packedTones = Int32List.fromList([
        for (final color in tones) color.toARGB32(),
      ]);
      final filtered = ui.Paint()
        ..color = const ui.Color(0x80ffffff)
        ..colorFilter = const ui.ColorFilter.mode(
          ui.Color(0xffff0000),
          ui.BlendMode.srcIn,
        );
      final frames = <int>[];
      for (final draw in <void Function(ui.Canvas)>[
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          null,
          null,
          null,
          defaults,
        ),
        (canvas) =>
            canvas.drawAtlas(source, transforms, clips, null, null, hint, hard),
        (canvas) =>
            canvas.drawAtlas(source, transforms, clips, null, null, null, half),
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          tones,
          ui.BlendMode.srcIn,
          null,
          half,
        ),
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          tones,
          ui.BlendMode.src,
          null,
          half,
        ),
        (canvas) => canvas.drawRawAtlas(
          source,
          packedTransforms,
          packedClips,
          null,
          null,
          null,
          defaults,
        ),
        (canvas) => canvas.drawRawAtlas(
          source,
          packedTransforms,
          packedClips,
          packedTones,
          ui.BlendMode.srcIn,
          null,
          half,
        ),
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          tones,
          ui.BlendMode.dst,
          null,
          half,
        ),
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          tones,
          ui.BlendMode.clear,
          null,
          half,
        ),
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          tones,
          ui.BlendMode.srcIn,
          null,
          filtered,
        ),
        (canvas) => canvas.drawAtlas(
          source,
          transforms,
          clips,
          tones,
          ui.BlendMode.overlay,
          null,
          defaults,
        ),
      ]) {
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
      File('$dir/atlas.rgba').writeAsBytesSync(frames);
    });
  });
}
