import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('an interpolated linear border paints only three mirrored segments', () async {
    const from = LinearBorder(
      side: BorderSide(color: Color(0xff1ce647), width: 2),
      start: LinearBorderEdge(size: 0.5, alignment: -1),
      top: LinearBorderEdge(size: 0.5, alignment: -1),
    );
    const to = LinearBorder(
      side: BorderSide(color: Color(0xff1ce647), width: 6),
      start: LinearBorderEdge(size: 0.5, alignment: 1),
      bottom: LinearBorderEdge(size: 0.5, alignment: 1),
    );
    for (final (a, b) in [(from, to), (to, from)]) {
      final decoration = ShapeDecoration.lerp(
        ShapeDecoration(shape: a),
        ShapeDecoration(shape: b),
        0.5,
      )!;
      for (final direction in TextDirection.values) {
        final recorder = ui.PictureRecorder();
        final painter = decoration.createBoxPainter(() {});
        painter.paint(
          Canvas(recorder),
          Offset.zero,
          ImageConfiguration(
            size: const Size(80, 60),
            textDirection: direction,
          ),
        );
        painter.dispose();
        final picture = recorder.endRecording();
        final image = picture.toImageSync(80, 60);
        final bytes = (await image.toByteData())!;
        for (var y = 0; y < 60; y++) {
          for (var x = 0; x < 80; x++) {
            final logicalX = direction == TextDirection.ltr ? x : 79 - x;
            final hasInk =
                (logicalX < 4 && y >= 13 && y < 39) ||
                (logicalX < 20 && y < 4) ||
                (logicalX >= 60 && y >= 56);
            final actual = bytes.getUint32(4 * (y * 80 + x));
            final expected = hasInk ? 0x1ce647ff : 0;
            if (actual != expected) {
              fail(
                '$direction ($x,$y) was ${actual.toRadixString(16)}, expected ${expected.toRadixString(16)}',
              );
            }
          }
        }
        image.dispose();
        picture.dispose();
      }
    }
  });
}
