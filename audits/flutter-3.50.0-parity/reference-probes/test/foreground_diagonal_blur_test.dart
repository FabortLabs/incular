import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An image filter Gaussian follows a diagonal widget transform', (
    tester,
  ) async {
    const key = ValueKey('capture');
    Future<List<int>> capture(
      double angle,
      double sigmaY, {
      bool wrapped = false,
    }) async {
      final placed = Transform.rotate(
        angle: angle,
        child: ImageFiltered(
          imageFilter: ui.ImageFilter.blur(sigmaX: 4, sigmaY: sigmaY),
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
        final profile = [(19, 19), (28, 28), (19, 28), (28, 19), (21, 26)]
            .map((p) => data.getUint8((p.$2 * image.width + p.$1) * 4 + 3))
            .toList();
        image.dispose();
        return profile;
      }))!;
    }

    final flat = await capture(0, 0);
    expect(flat.take(4), [0, 0, 0, 0]);
    final single = await capture(math.pi / 4, 0);
    expect(single[0], greaterThan(20));
    expect(single[1], greaterThan(20));
    expect(single[2], 0);
    expect(single[3], 0);
    final dual = await capture(math.pi / 4, 2);
    expect(dual[4], greaterThan(single[4]));
    expect(await capture(math.pi / 4, 0, wrapped: true), single);
  });
}
