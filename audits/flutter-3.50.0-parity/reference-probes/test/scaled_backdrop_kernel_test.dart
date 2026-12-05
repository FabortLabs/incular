import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('BackdropFilter Gaussian axes follow scales and quarter turns', (
    tester,
  ) async {
    const key = ValueKey('capture');
    Future<List<int>> profile(
      double scale,
      double sigma,
      bool vertical, {
      int quarter = 0,
    }) async {
      final localVertical = vertical != (quarter != 0);
      final placement = quarter == 0
          ? Matrix4.diagonal3Values(
              vertical ? 1 : scale,
              vertical ? scale : 1,
              1,
            )
          : (Matrix4.identity()
              ..setEntry(0, 0, 0)
              ..setEntry(1, 1, 0)
              ..setEntry(0, 1, -quarter.toDouble())
              ..setEntry(1, 0, quarter.toDouble()));
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: key,
            child: SizedBox(
              width: 64,
              height: 64,
              child: Directionality(
                textDirection: TextDirection.ltr,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    const ColoredBox(color: Color(0xff0000ff)),
                    Positioned(
                      left: 0,
                      top: 0,
                      bottom: vertical ? null : 0,
                      right: vertical ? 0 : null,
                      width: vertical ? null : 32,
                      height: vertical ? 32 : null,
                      child: const ColoredBox(color: Color(0xffff0000)),
                    ),
                    ClipRect(
                      child: Transform(
                        transform: placement,
                        alignment: quarter == 0
                            ? Alignment.topLeft
                            : Alignment.center,
                        child: BackdropFilter(
                          filter: ui.ImageFilter.blur(
                            sigmaX: localVertical ? 0 : sigma,
                            sigmaY: localVertical ? sigma : 0,
                          ),
                          blendMode: BlendMode.src,
                          child: const SizedBox.expand(),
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
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      return (await tester.runAsync(() async {
        final image = await boundary.toImage();
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        final row = List<int>.generate(
          20,
          (i) => data.getUint8(
            ((vertical
                    ? (i + 22) * image.width + 20
                    : 20 * image.width + i + 22)) *
                4,
          ),
        );
        image.dispose();
        return row;
      }))!;
    }

    for (final vertical in [false, true]) {
      final base = await profile(1, 2, vertical);
      final explicit = await profile(1, 4, vertical);
      final transformed = await profile(2, 2, vertical);
      expect(transformed, explicit);
      expect(base, isNot(explicit));
      for (final quarter in [1, -1]) {
        expect(await profile(1, 4, vertical, quarter: quarter), explicit);
      }
    }
  });
}
