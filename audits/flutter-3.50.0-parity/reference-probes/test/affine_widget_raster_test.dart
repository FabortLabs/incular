import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const red = Color(0xffff0000);
const green = Color(0xff00ff00);
const blue = Color(0xff0000ff);
const colors = [red, green, blue];
const full = [
  Rect.fromLTWH(220, 170, 48, 32),
  Rect.fromLTWH(460, 290, 80, 40),
  Rect.fromLTWH(330, 400, 52, 40),
];
const halfSource = [
  Rect.fromLTWH(40, 36, 48, 32),
  Rect.fromLTWH(208, 100, 80, 40),
  Rect.fromLTWH(282, 192, 40, 26),
];

Widget markers(List<Rect> geometry) => RepaintBoundary(
  child: Stack(
    fit: StackFit.expand,
    children: [
      for (var i = 0; i < geometry.length; i++)
        Positioned.fromRect(
          rect: geometry[i],
          child: ColoredBox(color: colors[i]),
        ),
    ],
  ),
);

void main() {
  testWidgets(
    'Affine widget transforms paint the exact original viewport geometry',
    (tester) async {
      final key = GlobalKey();
      final content = markers(full);
      final half = Center(
        child: SizedBox(
          width: 400,
          height: 300,
          child: ClipRect(
            child: Transform(
              transform: Matrix4.diagonal3Values(.5, .5, 1),
              child: markers(halfSource),
            ),
          ),
        ),
      );
      for (final (widget, expected) in [
        (Transform.rotate(angle: 0, child: content), full),
        (
          Transform.rotate(angle: math.pi / 2, child: content),
          const [
            Rect.fromLTWH(498, 120, 32, 48),
            Rect.fromLTWH(370, 360, 40, 80),
            Rect.fromLTWH(260, 230, 40, 52),
          ],
        ),
        (
          Transform.rotate(angle: math.pi, child: content),
          const [
            Rect.fromLTWH(532, 398, 48, 32),
            Rect.fromLTWH(260, 270, 80, 40),
            Rect.fromLTWH(418, 160, 52, 40),
          ],
        ),
        (
          Transform.rotate(angle: 3 * math.pi / 2, child: content),
          const [
            Rect.fromLTWH(270, 432, 32, 48),
            Rect.fromLTWH(390, 160, 40, 80),
            Rect.fromLTWH(500, 318, 40, 52),
          ],
        ),
        (
          Transform.translate(offset: const Offset(100, 50), child: content),
          const [
            Rect.fromLTWH(320, 220, 48, 32),
            Rect.fromLTWH(560, 340, 80, 40),
            Rect.fromLTWH(430, 450, 52, 40),
          ],
        ),
        (
          half,
          const [
            Rect.fromLTWH(220, 168, 24, 16),
            Rect.fromLTWH(304, 200, 40, 20),
            Rect.fromLTWH(341, 246, 20, 13),
          ],
        ),
      ]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: RepaintBoundary(key: key, child: widget),
          ),
        );
        final layer = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(key),
        );
        await tester.runAsync(() async {
          final image = await layer.toImage();
          try {
            expect((image.width, image.height), (800, 600));
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            for (var y = 0; y < 600; y++) {
              for (var x = 0; x < 800; x++) {
                var argb = 0;
                for (var i = 0; i < expected.length; i++) {
                  if (expected[i].contains(Offset(x + .5, y + .5))) {
                    argb = colors[i].toARGB32();
                    break;
                  }
                }
                final at = 4 * (y * 800 + x);
                final pixel =
                    data.getUint8(at + 3) << 24 |
                    data.getUint8(at) << 16 |
                    data.getUint8(at + 1) << 8 |
                    data.getUint8(at + 2);
                if (pixel != argb) {
                  fail(
                    '${widget.runtimeType}: pixel ($x,$y) is $pixel; expected $argb',
                  );
                }
              }
            }
          } finally {
            image.dispose();
          }
        });
      }
    },
  );
}
