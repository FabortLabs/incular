import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('BackdropFilter Gaussian axes follow independent scaling', (
    tester,
  ) async {
    const key = ValueKey('capture');
    Future<List<int>> profile(double scale, double sigma, bool vertical) async {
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
                      child: Transform.scale(
                        scaleX: vertical ? 1 : scale,
                        scaleY: vertical ? scale : 1,
                        alignment: Alignment.topLeft,
                        child: BackdropFilter(
                          filter: ui.ImageFilter.blur(
                            sigmaX: vertical ? 0 : sigma,
                            sigmaY: vertical ? sigma : 0,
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
    }
  });
}
