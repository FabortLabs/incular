import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Isolated backdrop sampling with an earlier sibling', (
    tester,
  ) async {
    final key = GlobalKey();
    var sample = 0;
    const expected = [
      [
        [32, 0, 223, 255],
        [0, 0, 255, 255],
        [128, 128, 126, 255],
        [0, 0, 255, 255],
      ],
      [
        [32, 48, 175, 255],
        [0, 0, 255, 255],
        [128, 128, 126, 255],
        [0, 0, 255, 255],
      ],
      [
        [16, 48, 175, 255],
        [0, 0, 255, 255],
        [128, 128, 126, 255],
        [0, 0, 255, 255],
      ],
      [
        [57, 0, 198, 144],
        [0, 0, 255, 128],
        [171, 171, 84, 191],
        [0, 0, 255, 128],
      ],
      [
        [49, 73, 134, 168],
        [0, 0, 255, 128],
        [171, 171, 84, 191],
        [0, 0, 255, 128],
      ],
      [
        [24, 73, 134, 168],
        [0, 0, 255, 128],
        [171, 171, 84, 191],
        [0, 0, 255, 128],
      ],
      [
        [255, 0, 0, 32],
        [0, 0, 0, 0],
        [255, 255, 0, 128],
        [0, 0, 0, 0],
      ],
      [
        [102, 153, 0, 80],
        [0, 0, 0, 0],
        [255, 255, 0, 128],
        [0, 0, 0, 0],
      ],
      [
        [51, 153, 0, 80],
        [0, 0, 0, 0],
        [255, 255, 0, 128],
        [0, 0, 0, 0],
      ],
    ];
    for (final background in [0xff0000ff, 0x800000ff, 0x00000000]) {
      for (final mode in [
        ui.BlendMode.src,
        ui.BlendMode.srcOver,
        ui.BlendMode.multiply,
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
                    fit: StackFit.expand,
                    children: [
                      ColoredBox(color: ui.Color(background)),
                      Positioned.fromRect(
                        rect: const ui.Rect.fromLTWH(3, 3, 10, 10),
                        child: Opacity(
                          opacity: 0.5,
                          child: Stack(
                            fit: StackFit.expand,
                            children: [
                              const Positioned(
                                left: 0,
                                top: 0,
                                width: 4,
                                height: 6,
                                child: ColoredBox(color: ui.Color(0x8000ff00)),
                              ),
                              ClipRect(
                                child: BackdropFilter(
                                  filter: const ui.ColorFilter.matrix([
                                    0,
                                    1,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    1,
                                    0,
                                    0,
                                    1,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0,
                                    0.5,
                                    0,
                                  ]),
                                  blendMode: mode,
                                  child: const SizedBox.expand(),
                                ),
                              ),
                              const Positioned(
                                left: 3,
                                top: 3,
                                width: 4,
                                height: 5,
                                child: ColoredBox(color: ui.Color(0xffffff00)),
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
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final pixels = (await tester.runAsync(() async {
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
        List<int> pixel(int x, int y) {
          final i = (y * 16 + x) * 4;
          return pixels.sublist(i, i + 4);
        }

        expect(
          [pixel(4, 4), pixel(10, 4), pixel(8, 7), pixel(0, 0)],
          expected[sample++],
          reason: 'background ${background.toRadixString(16)}, mode $mode',
        );
      }
    }
  });
}
