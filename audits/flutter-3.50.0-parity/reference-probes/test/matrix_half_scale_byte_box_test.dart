// Isolate byte rounding at an aligned 2× reduction, without text or AA.
import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Half-scale averages the premultiplied box and truncates', (
    WidgetTester tester,
  ) async {
    List<int> red(int r, [int a = 255]) => [r, 0, 0, a];
    List<int> blue(int a) => [0, 0, 255, a];
    final source = Uint8List.fromList([
      ...red(0),
      ...red(2),
      ...blue(255),
      ...blue(255),
      ...red(0),
      ...red(0),
      ...blue(0),
      ...blue(0),
      ...red(255),
      ...blue(129),
      ...blue(9),
      ...blue(1),
      ...red(255, 65),
      ...red(0, 0),
      ...blue(0),
      ...blue(1),
    ]);
    // PixelFormat.rgba8888 accepts premultiplied bytes, unlike the Rust
    // image constructor used by the corresponding mounted test.
    for (var at = 0; at < source.length; at += 4) {
      for (var channel = 0; channel < 3; channel++) {
        source[at + channel] =
            (source[at + channel] * source[at + 3] + 127) ~/ 255;
      }
    }
    final image = (await tester.runAsync(() async {
      final done = Completer<ui.Image>();
      ui.decodeImageFromPixels(
        source,
        4,
        4,
        ui.PixelFormat.rgba8888,
        done.complete,
      );
      return done.future;
    }))!;
    addTearDown(image.dispose);
    final key = GlobalKey();
    await tester.pumpWidget(
      Directionality(
        textDirection: ui.TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox.square(
            dimension: 8,
            child: RepaintBoundary(
              key: key,
              child: Stack(
                children: [
                  Positioned(
                    left: 2,
                    top: 2,
                    width: 4,
                    height: 4,
                    child: ImageFiltered(
                      imageFilter: ui.ImageFilter.matrix(
                        Matrix4.diagonal3Values(0.5, 0.5, 1).storage,
                      ),
                      child: RawImage(
                        image: image,
                        alignment: Alignment.topLeft,
                        filterQuality: ui.FilterQuality.none,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    await tester.runAsync(() async {
      final boundary =
          key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final frame = await boundary.toImage();
      try {
        expect((frame.width, frame.height), (8, 8));
        final data = (await frame.toByteData(
          format: ui.ImageByteFormat.rawStraightRgba,
        ))!;
        final bytes = data.buffer.asUint8List(
          data.offsetInBytes,
          data.lengthInBytes,
        );
        for (var y = 0; y < 8; y++) {
          for (var x = 0; x < 8; x++) {
            final expected = switch ((x, y)) {
              (2, 2) => red(0),
              (3, 2) => blue(127),
              (2, 3) => [182, 0, 73, 112],
              (3, 3) => blue(2),
              _ => [0, 0, 0, 0],
            };
            final at = (y * 8 + x) * 4;
            expect(bytes.sublist(at, at + 4), expected, reason: 'at $x,$y');
          }
        }
      } finally {
        frame.dispose();
      }
    });
  });
}
