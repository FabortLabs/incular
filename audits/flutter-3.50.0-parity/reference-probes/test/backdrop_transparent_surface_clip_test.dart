import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A clipped backdrop on a transparent surface exceeds its child', (
    tester,
  ) async {
    final key = GlobalKey();
    final frames = <int>[];
    for (final mode in [ui.BlendMode.srcOver, ui.BlendMode.src]) {
      Element? clipElement;
      for (final (left, top, enabled) in [
        (3.0, 3.0, true),
        (1.0, 4.0, true),
        (1.0, 4.0, false),
        (1.0, 4.0, true),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox.square(
                dimension: 16,
                child: RepaintBoundary(
                  key: key,
                  child: Stack(
                    children: [
                      Positioned(
                        left: left,
                        top: top,
                        width: 10,
                        height: 10,
                        child: ClipRect(
                          key: const ValueKey('retained-backdrop-clip'),
                          child: BackdropFilter(
                            enabled: enabled,
                            filter: const ui.ColorFilter.mode(
                              ui.Color(0x80ff0000),
                              ui.BlendMode.src,
                            ),
                            blendMode: mode,
                            child: Stack(
                              children: [
                                Positioned(
                                  left: 7.0 - left,
                                  top: 6.0 - top,
                                  width: 3,
                                  height: 4,
                                  child: const ColoredBox(
                                    color: ui.Color(0xff00ff00),
                                  ),
                                ),
                              ],
                            ),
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
        final mountedClip = tester.element(
          find.byKey(const ValueKey('retained-backdrop-clip')),
        );
        clipElement ??= mountedClip;
        expect(mountedClip, same(clipElement));
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final rgba = (await tester.runAsync(() async {
          final image = await boundary.toImage();
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            return List.generate(data.lengthInBytes, data.getUint8);
          } finally {
            image.dispose();
          }
        }))!;
        for (var y = 0; y < 16; y++) {
          for (var x = 0; x < 16; x++) {
            final i = (y * 16 + x) * 4;
            final expected = x >= 7 && x < 10 && y >= 6 && y < 10
                ? [0, 255, 0, 255]
                : enabled &&
                      x >= left &&
                      x < left + 10 &&
                      y >= top &&
                      y < top + 10
                ? [255, 0, 0, 128]
                : [0, 0, 0, 0];
            expect(
              rgba.sublist(i, i + 4),
              expected,
              reason: '$mode at ($x,$y)',
            );
          }
        }
        frames.addAll(rgba);
      }
    }
    final output = Platform.environment['INCULAR_TRANSPARENT_BACKDROP_OUTPUT'];
    if (output != null) File(output).writeAsBytesSync(frames);
  });
}
