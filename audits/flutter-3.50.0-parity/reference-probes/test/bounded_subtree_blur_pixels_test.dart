import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Bounded child blur cuts off neighbouring color before normalizing alpha', (
    WidgetTester tester,
  ) async {
    final key = GlobalKey();
    for (final sigma in <double>[0, 1]) {
      await tester.pumpWidget(
        Center(
          child: RepaintBoundary(
            key: key,
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: SizedBox(
                width: 24,
                height: 20,
                child: Stack(
                  children: <Widget>[
                    Positioned(
                      left: 8,
                      top: 7,
                      width: 8,
                      height: 6,
                      child: ImageFiltered(
                        imageFilter: ui.ImageFilter.blur(
                          sigmaX: sigma,
                          tileMode: ui.TileMode.decal,
                          bounds: const Rect.fromLTWH(0, 0, 4, 6),
                        ),
                        child: const Row(
                          children: <Widget>[
                            Expanded(
                              child: SizedBox.expand(child: ColoredBox(color: Color(0x80ff0000))),
                            ),
                            Expanded(
                              child: SizedBox.expand(child: ColoredBox(color: Color(0xff0000ff))),
                            ),
                          ],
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
      final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await boundary.toImage();
        final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
        final samples = <int>[for (var x = 4; x < 21; x++) data.getUint32((10 * 24 + x) * 4)];
        final impeller = Platform.environment['FLUTTER_TEST_IMPELLER'] == 'true';
        const unfiltered = <int>[
          0,
          0,
          0,
          0,
          0xff000080,
          0xff000080,
          0xff000080,
          0xff000080,
          0x0000ffff,
          0x0000ffff,
          0x0000ffff,
          0x0000ffff,
          0,
          0,
          0,
          0,
          0,
        ];
        const bounded = <int>[
          0,
          0,
          0,
          0xff0000ff,
          0xff0000ff,
          0xff0000ff,
          0xff0000ff,
          0xff0000ff,
          0xff0000ff,
          0xff0000ff,
          0,
          0,
          0,
          0,
          0,
          0,
          0,
        ];
        // The pinned Skia conversion drops the sampling rectangle.
        const fallback = <int>[
          0,
          0xff000001,
          0xff000007,
          0xff000026,
          0xff00005a,
          0xfd000279,
          0xe3001c87,
          0x8a0076a6,
          0x2d00d1d9,
          0x0700f8f6,
          0x0100fef0,
          0x0000ffb2,
          0x0000ff4d,
          0x0000ff0f,
          0x0000ff01,
          0,
          0,
        ];
        expect(samples, sigma == 0 ? unfiltered : (impeller ? bounded : fallback));
        image.dispose();
      });
    }
  });
}
