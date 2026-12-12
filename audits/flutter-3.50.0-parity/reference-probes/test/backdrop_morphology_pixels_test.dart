import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Backdrop morphology samples the backdrop then clips the new result', (
    WidgetTester tester,
  ) async {
    const width = 16;
    const height = 14;
    const black = Color(0xff000000);
    const red = Color(0xffff0000);
    final key = GlobalKey();
    for (final dilate in <bool>[true, false]) {
      final filter = dilate
          ? ui.ImageFilter.dilate(radiusX: 2, radiusY: 1)
          : ui.ImageFilter.erode(radiusX: 2, radiusY: 1);
      await tester.pumpWidget(
        Center(
          child: RepaintBoundary(
            key: key,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: SizedBox(
                width: width.toDouble(),
                height: height.toDouble(),
                child: Stack(
                  fit: StackFit.expand,
                  children: <Widget>[
                    const ColoredBox(color: black),
                    const Positioned(
                      left: 4,
                      top: 4,
                      width: 8,
                      height: 6,
                      child: ColoredBox(color: red),
                    ),
                    Positioned(
                      left: 8,
                      top: 2,
                      width: 7,
                      height: 10,
                      child: ClipRect(
                        child: BackdropFilter(filter: filter, child: const SizedBox.expand()),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await boundary.toImage(pixelRatio: 1);
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        expect((image.width, image.height), (width, height));
        for (var y = 0; y < height; y++) {
          for (var x = 0; x < width; x++) {
            final clipped = x >= 8 && x < 15 && y >= 2 && y < 12;
            final reach = clipped ? (dilate ? 1 : -1) : 0;
            final expected =
                x >= 4 - 2 * reach && x < 12 + 2 * reach && y >= 4 - reach && y < 10 + reach;
            expect(
              bytes.getUint32((y * width + x) * 4),
              expected ? 0xff0000ff : 0x000000ff,
              reason: '($x,$y) dilate=$dilate',
            );
          }
        }
        image.dispose();
      });
    }
  });

  testWidgets('The rotated filter footprint follows its local axes on a backdrop', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    for (final enabled in <bool>[false, true]) {
      await tester.pumpWidget(
        Center(
          child: RepaintBoundary(
            key: key,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: SizedBox.square(
                dimension: 40,
                child: Stack(
                  fit: StackFit.expand,
                  children: <Widget>[
                    const ColoredBox(color: Color(0xff000000)),
                    Positioned(
                      left: 15,
                      top: 17,
                      width: 10,
                      height: 6,
                      child: Transform.rotate(
                        angle: math.pi / 4,
                        child: const ColoredBox(color: Color(0xffff0000)),
                      ),
                    ),
                    Transform.rotate(
                      angle: math.pi / 4,
                      child: BackdropFilter(
                        filter: ui.ImageFilter.dilate(radiusX: 5, radiusY: 0.24),
                        enabled: enabled,
                        child: const SizedBox.expand(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await boundary.toImage(pixelRatio: 1);
        final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        final samples = <int>[
          for (final (x, y) in [
            (20, 20),
            (25, 25),
            (26, 26),
            (27, 27),
            (25, 15),
            (20, 26),
            (26, 20),
            (13, 13),
          ])
            bytes.getUint8((y * image.width + x) * 4),
        ];
        expect(
          samples,
          enabled ? <int>[255, 255, 234, 41, 0, 16, 13, 234] : <int>[255, 0, 0, 0, 0, 0, 0, 0],
        );
        image.dispose();
      });
    }
  });
}
