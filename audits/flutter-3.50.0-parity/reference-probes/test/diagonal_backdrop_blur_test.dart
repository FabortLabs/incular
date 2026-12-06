import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testBackdropPlacement(bounded: false);
  testBackdropPlacement(bounded: true);
}

void testBackdropPlacement({required bool bounded}) {
  final name = bounded
      ? 'A bounded backdrop blur uses both target axes'
      : 'A diagonal backdrop blur follows the filter axes';
  testWidgets(name, (tester) async {
    const key = ValueKey('capture');
    Future<List<int>> capture(
      double angle, {
      double sigmaX = 4,
      double sigmaY = 0,
      bool clipped = false,
      double shear = 0,
    }) async {
      final effect = ClipRect(
        child: Transform(
          transform: shear == 0
              ? Matrix4.rotationZ(angle)
              : (Matrix4.identity()..setEntry(0, 1, shear)),
          alignment: Alignment.center,
          child: BackdropFilter(
            filter: ui.ImageFilter.blur(
              sigmaX: sigmaX,
              sigmaY: sigmaY,
              tileMode: bounded ? ui.TileMode.decal : null,
              bounds: bounded ? const Rect.fromLTWH(21, 21, 6, 6) : null,
            ),
            blendMode: BlendMode.src,
            child: const SizedBox.expand(),
          ),
        ),
      );
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: key,
            child: SizedBox.square(
              dimension: 48,
              child: Directionality(
                textDirection: TextDirection.ltr,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    const ColoredBox(color: Color(0xff000000)),
                    const Positioned(
                      left: 22,
                      top: 22,
                      width: 4,
                      height: 4,
                      child: ColoredBox(color: Color(0xffff0000)),
                    ),
                    if (clipped)
                      Positioned(
                        left: 26,
                        top: 26,
                        width: 8,
                        height: 8,
                        child: effect,
                      )
                    else
                      effect,
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      return (await tester.runAsync(() async {
        final image = await boundary.toImage();
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        final samples =
            [
                  (23, 23),
                  (19, 19),
                  (28, 28),
                  (19, 28),
                  (28, 19),
                  (19, 23),
                  (28, 23),
                  (21, 26),
                  (27, 28),
                  (20, 19),
                  (20, 28),
                  (27, 19),
                  (33, 33),
                  (14, 14),
                  (33, 14),
                  (14, 33),
                ]
                .map(
                  (point) =>
                      data.getUint8((point.$2 * image.width + point.$1) * 4),
                )
                .toList();
        image.dispose();
        return samples;
      }))!;
    }

    final flat = await capture(0);
    final diagonal = await capture(math.pi / 4);
    if (bounded) {
      expect(flat.skip(1).take(4), [0, 0, 0, 0]);
      if (Platform.environment['FLUTTER_TEST_IMPELLER'] == 'true') {
        expect(diagonal.skip(1).take(4), everyElement(greaterThan(0)));
        expect(await capture(-math.pi / 4), diagonal);
        final dual = await capture(math.pi / 4, sigmaY: 4);
        expect(dual.skip(1).take(4), [0, 0, 0, 0]);
      } else {
        expect(diagonal[1], greaterThan(0));
        expect(diagonal[2], greaterThan(0));
        expect(diagonal.skip(3).take(2), [0, 0]);
      }
      return;
    }
    expect(flat[1], 0);
    expect(flat[2], 0);
    expect(diagonal[1], greaterThan(0));
    expect(diagonal[2], greaterThan(0));
    expect(diagonal[3], 0);
    expect(diagonal[4], 0);
    final reversed = await capture(-math.pi / 4);
    final localY = await capture(math.pi / 4, sigmaX: 0, sigmaY: 4);
    expect(reversed, localY);
    expect(reversed[1], 0);
    expect(reversed[3], greaterThan(0));
    final dual = await capture(math.pi / 4, sigmaY: 2);
    expect(dual[7], greaterThan(diagonal[7]));
    expect(dual[1], greaterThan(15));
    final clipped = await capture(math.pi / 4, clipped: true);
    expect(clipped[0], 255);
    expect(clipped[2], 39);
    final sheared = await capture(0, sigmaX: 0, sigmaY: 4, shear: 0.75);
    expect(sheared[8], greaterThan(20));
    expect(sheared[9], greaterThan(20));
    expect(sheared[3], 0);
    expect(sheared[4], 0);
    final dualShear = await capture(0, sigmaX: 2, sigmaY: 4, shear: 0.75);
    expect(dualShear[8], greaterThan(dualShear[10] + 10));
    expect(dualShear[9], greaterThan(dualShear[11] + 10));
    final wide = await capture(math.pi / 4, sigmaX: 18);
    expect(wide[12], greaterThan(5));
    expect(wide[13], greaterThan(5));
    expect(wide[14], 0);
    expect(wide[15], 0);
    final wideDual = await capture(math.pi / 4, sigmaX: 18, sigmaY: 12);
    expect(wideDual[14], greaterThan(0));
    expect(wideDual[15], greaterThan(0));
    final wideClipped = await capture(math.pi / 4, sigmaX: 18, clipped: true);
    expect(wideClipped[0], 255);
    expect(wideClipped[2], greaterThan(5));
  });
}
