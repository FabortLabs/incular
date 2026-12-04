import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Radial and sweep shaders use mesh texture coordinates', (
    tester,
  ) async {
    final output = Platform.environment['INCULAR_CANVAS_VERTICES_OUTPUT']!;
    await tester.runAsync(() async {
      const positions = [ui.Offset(2, 2), ui.Offset(13, 2), ui.Offset(13, 13)];
      const texture = [ui.Offset(-2, 4), ui.Offset(13, 4), ui.Offset(13, 15)];
      const colors = [ui.Color(0x80ffffff), ui.Color(0xff0000ff)];
      final bytes = <int>[];
      for (var i = 0; i < 4; i++) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        final vertices = ui.Vertices(
          ui.VertexMode.triangles,
          positions,
          textureCoordinates: i.isOdd ? texture : null,
        );
        final shader = switch (i) {
          0 => ui.Gradient.radial(const ui.Offset(8, 6), 7, colors),
          1 => ui.Gradient.radial(
            const ui.Offset(8, 6),
            7,
            colors,
            null,
            ui.TileMode.mirror,
          ),
          2 => ui.Gradient.sweep(const ui.Offset(8, 6), colors),
          _ => ui.Gradient.sweep(
            const ui.Offset(8, 6),
            colors,
            null,
            ui.TileMode.decal,
            0,
            1.5 * math.pi,
          ),
        };
        final paint = ui.Paint()
          ..shader = shader
          ..color = const ui.Color(0x99000000);
        canvas.drawVertices(vertices, ui.BlendMode.src, paint);
        final picture = recorder.endRecording();
        final image = await picture.toImage(16, 16);
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        bytes.addAll(
          data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
        );
        vertices.dispose();
        image.dispose();
        picture.dispose();
      }
      File('$output/vertices-radial-sweep.rgba').writeAsBytesSync(bytes);
    });
  });
}
