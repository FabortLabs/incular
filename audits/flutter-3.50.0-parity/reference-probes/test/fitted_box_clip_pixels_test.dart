import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('FittedBox clips cover and none only when requested', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(160, 160);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final boundary = GlobalKey();

    Future<void> check(
      Size outer,
      Size inner,
      BoxFit fit,
      Clip clip,
      Size visible,
    ) async {
      await tester.pumpWidget(
        RepaintBoundary(
          key: boundary,
          child: Center(
            child: SizedBox.fromSize(
              size: outer,
              child: FittedBox(
                fit: fit,
                clipBehavior: clip,
                child: SizedBox.fromSize(
                  size: inner,
                  child: const RepaintBoundary(
                    child: ColoredBox(color: Color(0xffff0000)),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final render = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundary),
      );
      final left = ((160 - visible.width) / 2).round();
      final top = ((160 - visible.height) / 2).round();
      await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          expect((image.width, image.height), (160, 160));
          final pixels = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          for (var y = 0; y < 160; y++) {
            for (var x = 0; x < 160; x++) {
              final ink =
                  x >= left &&
                  x < left + visible.width &&
                  y >= top &&
                  y < top + visible.height;
              final observed = pixels.getUint32((y * 160 + x) * 4);
              if (observed != (ink ? 0xff0000ff : 0)) {
                fail(
                  '$fit $clip $outer -> $inner: incorrect pixel at ($x,$y), ${observed.toRadixString(16)}',
                );
              }
            }
          }
        } finally {
          image.dispose();
        }
      });
    }

    await check(
      const Size(100, 10),
      const Size(50, 50),
      BoxFit.contain,
      Clip.none,
      const Size(10, 10),
    );
    await check(
      const Size(100, 10),
      const Size(10, 50),
      BoxFit.cover,
      Clip.hardEdge,
      const Size(100, 10),
    );
    await check(
      const Size(10, 100),
      const Size(50, 10),
      BoxFit.cover,
      Clip.hardEdge,
      const Size(10, 100),
    );
    await check(
      const Size(100, 10),
      const Size(10, 50),
      BoxFit.cover,
      Clip.none,
      const Size(100, 160),
    );
    for (final outerWidth in [10.0, 50.0, 100.0]) {
      for (final outerHeight in [10.0, 50.0, 100.0]) {
        for (final innerWidth in [10.0, 50.0, 100.0]) {
          for (final innerHeight in [10.0, 50.0, 100.0]) {
            await check(
              Size(outerWidth, outerHeight),
              Size(innerWidth, innerHeight),
              BoxFit.none,
              Clip.hardEdge,
              Size(
                math.min(outerWidth, innerWidth),
                math.min(outerHeight, innerHeight),
              ),
            );
          }
        }
      }
    }
  });
}
