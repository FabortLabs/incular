import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

const ink = Color(0xff1ce647);
const box = Rect.fromLTWH(0, 0, 100, 60);

void main() {
  test('dynamic linear borders paint only the intermediate top and bottom segments', () async {
    const top = LinearBorder(
      side: BorderSide(color: ink, width: 2),
      top: LinearBorderEdge(),
    );
    const bottom = LinearBorder(
      side: BorderSide(color: ink, width: 6),
      bottom: LinearBorderEdge(),
    );
    for (final (a, b, t) in [(top, bottom, 0.25), (bottom, top, 0.75)]) {
      for (final value in [
        ShapeBorder.lerp(a, b, t),
        OutlinedBorder.lerp(a, b, t),
      ]) {
        expect(value, isA<LinearBorder>());
        final outline = value! as LinearBorder;
        expect(outline.side.width, 3);
        expect(outline.top!.size, 0.75);
        expect(outline.bottom!.size, 0.25);
        final recorder = ui.PictureRecorder();
        final canvas = Canvas(recorder)
          ..drawColor(const Color(0xffffffff), BlendMode.src);
        outline.paint(canvas, box, textDirection: TextDirection.ltr);
        final picture = recorder.endRecording();
        final raster = await picture.toImage(100, 60);
        picture.dispose();
        try {
          final bytes = (await raster.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          ))!;
          for (int y = 0; y < 60; y++) {
            for (int x = 0; x < 100; x++) {
              final edge =
                  y < 3 && (x == 12 || x == 87) ||
                  y >= 57 && (x == 37 || x == 62);
              // The half-pixel end caps can blend into the backdrop. All
              // interior and exterior samples are exact.
              if (edge) {
                continue;
              }
              final painted =
                  y < 3 && x > 12 && x < 87 || y >= 57 && x > 37 && x < 62;
              final expected = painted ? 0x1ce647ff : 0xffffffff;
              final actual = bytes.getUint32(4 * (y * 100 + x));
              if (actual != expected) {
                fail(
                  'pixel ($x,$y): ${actual.toRadixString(16)} != ${expected.toRadixString(16)}',
                );
              }
            }
          }
        } finally {
          raster.dispose();
        }
      }
    }
  });

  test('dynamic beveled and continuous borders resolve their intermediate corners in both directions', () {
    for (final build
        in <OutlinedBorder Function(BorderSide, BorderRadiusGeometry)>[
          (side, radius) =>
              BeveledRectangleBorder(side: side, borderRadius: radius),
          (side, radius) =>
              ContinuousRectangleBorder(side: side, borderRadius: radius),
        ]) {
      OutlinedBorder shape(double width, double start, double end) => build(
        BorderSide(color: ink, width: width),
        BorderRadiusDirectional.only(
          topStart: Radius.circular(start),
          bottomEnd: Radius.circular(end),
        ),
      );
      final a = shape(2, 20, 4);
      final b = shape(6, 40, 12);
      final expected = shape(3, 25, 6);
      for (final (from, to, t) in [(a, b, 0.25), (b, a, 0.75)]) {
        final result = OutlinedBorder.lerp(from, to, t)!;
        expect(result.side, expected.side);
        for (final d in TextDirection.values) {
          for (final inside in [false, true]) {
            final actualPath = inside
                ? result.getInnerPath(box, textDirection: d)
                : result.getOuterPath(box, textDirection: d);
            final expectedPath = inside
                ? expected.getInnerPath(box, textDirection: d)
                : expected.getOuterPath(box, textDirection: d);
            for (double x = 0.5; x < 100; x += 4) {
              for (double y = 0.5; y < 60; y += 4) {
                final sample = Offset(x, y);
                expect(
                  actualPath.contains(sample),
                  expectedPath.contains(sample),
                );
              }
            }
          }
        }
      }
    }
  });
}
