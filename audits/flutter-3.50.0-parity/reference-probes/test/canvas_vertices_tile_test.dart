import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Canvas mesh tiles use texture space beyond the linear ramp', (
    tester,
  ) async {
    final output = Platform.environment['INCULAR_CANVAS_VERTICES_OUTPUT']!;
    await tester.runAsync(() async {
      const surface = [ui.Offset(2, 2), ui.Offset(13, 2), ui.Offset(13, 13)];
      const uv = [ui.Offset(-4, 0), ui.Offset(14, 0), ui.Offset(14, 11)];
      const colors = [ui.Color(0xffff0000), ui.Color(0xff0000ff)];
      final bytes = <int>[];
      for (final tile in [
        ui.TileMode.clamp,
        ui.TileMode.repeated,
        ui.TileMode.mirror,
        ui.TileMode.decal,
      ]) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        final vertices = ui.Vertices(
          ui.VertexMode.triangles,
          surface,
          textureCoordinates: uv,
        );
        final paint = ui.Paint()
          ..shader = ui.Gradient.linear(
            ui.Offset.zero,
            const ui.Offset(8, 0),
            colors,
            null,
            tile,
          );
        canvas.drawVertices(vertices, ui.BlendMode.modulate, paint);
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
      File('$output/vertices-tiles.rgba').writeAsBytesSync(bytes);
    });
  });
}
