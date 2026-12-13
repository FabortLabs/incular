import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Bounded diagonal Gaussian spreads into both target axes', (
    tester,
  ) async {
    const key = ValueKey('capture');
    Future<List<int>> capture(
      double angle, {
      double sigmaY = 0,
      bool wrapped = false,
    }) async {
      final placed = Transform.rotate(
        angle: angle,
        child: ImageFiltered(
          imageFilter: ui.ImageFilter.blur(
            sigmaX: 4,
            sigmaY: sigmaY,
            tileMode: ui.TileMode.decal,
            bounds: const Rect.fromLTWH(0, 0, 4, 4),
          ),
          child: const SizedBox.square(
            dimension: 4,
            child: ColoredBox(color: Color(0xffff0000)),
          ),
        ),
      );
      final paint = wrapped
          ? ColorFiltered(
              colorFilter: const ui.ColorFilter.mode(
                Color(0xff0000ff),
                BlendMode.srcIn,
              ),
              child: placed,
            )
          : placed;
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: key,
            child: SizedBox.square(dimension: 48, child: Center(child: paint)),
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
        final alpha = [(19, 19), (28, 28), (19, 28), (28, 19)]
            .map((p) => data.getUint8((p.$2 * image.width + p.$1) * 4 + 3))
            .toList();
        image.dispose();
        return alpha;
      }))!;
    }

    expect(await capture(0), [0, 0, 0, 0]);
    final diagonal = await capture(math.pi / 4);
    if (Platform.environment['FLUTTER_TEST_IMPELLER'] == 'true') {
      expect(diagonal, [255, 255, 255, 255]);
      expect(await capture(-math.pi / 4), diagonal);
      expect(await capture(math.pi / 4, sigmaY: 4), [0, 0, 0, 0]);
      expect(await capture(-math.pi / 4, sigmaY: 4), [0, 0, 0, 0]);
    } else {
      expect(diagonal, [34, 34, 0, 0]);
    }
    expect(await capture(math.pi / 4, wrapped: true), diagonal);
  });
}
