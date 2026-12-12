import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Canvas vertex topology and source colors', (tester) async {
    final output = Platform.environment['INCULAR_CANVAS_VERTICES_OUTPUT']!;
    await tester.runAsync(() async {
      const a = ui.Offset(2, 2);
      const b = ui.Offset(13, 2);
      const c = ui.Offset(13, 13);
      const d = ui.Offset(2, 13);
      const red = ui.Color(0xffff0000);
      const green = ui.Color(0xff00ff00);
      const blue = ui.Color(0xff0000ff);
      const white = ui.Color(0x80ffffff);
      final bytes = <int>[];
      for (var i = 0; i < 11; i++) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        final vertices = switch (i) {
          0 || 1 => ui.Vertices(
            ui.VertexMode.triangles,
            [a, b, c, d],
            indices: [0, 1, 2, 0, 2, 3],
            colors: i == 1 ? [red, green, blue, white] : null,
          ),
          2 => ui.Vertices(ui.VertexMode.triangleStrip, [a, b, d, c]),
          3 => ui.Vertices(ui.VertexMode.triangleFan, [a, b, c, d]),
          7 => ui.Vertices(ui.VertexMode.triangles, [a, b, c, a, b, c]),
          8 => ui.Vertices(ui.VertexMode.triangles, [a, b, c], indices: []),
          10 => ui.Vertices(
            ui.VertexMode.triangles,
            [a, b, c, a, b, c],
            colors: [red, red, red, blue, blue, blue],
          ),
          _ => ui.Vertices(
            ui.VertexMode.triangles,
            [a, b, c],
            colors: [red, green, blue],
            textureCoordinates: i == 6 ? [d, c, b] : null,
          ),
        };
        final paint = ui.Paint()
          ..color = i >= 7
              ? const ui.Color(0x80ff0000)
              : const ui.Color(0x80804020);
        if (i >= 4 && i <= 6) {
          paint.shader = ui.Gradient.linear(a, c, [white, red]);
        }
        canvas.drawVertices(vertices, switch (i) {
          4 => ui.BlendMode.src,
          5 => ui.BlendMode.dst,
          6 => ui.BlendMode.modulate,
          _ => ui.BlendMode.srcOver,
        }, paint);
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
      File('$output/vertices.rgba').writeAsBytesSync(bytes);
    });
  });
}
