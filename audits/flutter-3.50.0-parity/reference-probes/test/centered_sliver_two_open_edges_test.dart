import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('both lazy ranges around a reversed horizontal center', (
    tester,
  ) async {
    const center = ValueKey('center');
    final boundary = GlobalKey();
    const colors = [
      [Color(0xffff0000), Color(0xff00ff00)],
      [Color(0xff0000ff), Color(0xff00ffff)],
    ];
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final left = <int>[];
    final right = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.rtl,
        child: Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: boundary,
            child: SizedBox(
              width: 100,
              height: 200,
              child: CustomScrollView(
                scrollDirection: Axis.horizontal,
                center: center,
                cacheExtent: 20,
                controller: controller,
                slivers: [
                  SliverFixedExtentList.builder(
                    itemExtent: 40,
                    itemBuilder: (context, index) {
                      left.add(index);
                      return index < 8
                          ? ColoredBox(
                              key: ValueKey('leading $index'),
                              color: colors[0][index % 2],
                            )
                          : null;
                    },
                  ),
                  SliverFixedExtentList.builder(
                    key: center,
                    itemExtent: 40,
                    itemBuilder: (context, index) {
                      right.add(index);
                      return index < 5
                          ? ColoredBox(
                              key: ValueKey('trailing $index'),
                              color: colors[1][index % 2],
                            )
                          : null;
                    },
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    for (final (offset, min, max, key, x)
        in <(double?, double, double, String, double)>[
          (null, double.negativeInfinity, double.infinity, 'trailing 0', 60),
          (-315, -320, double.infinity, 'leading 7', 65),
          (85, double.negativeInfinity, 100, 'trailing 4', -15),
          (0, double.negativeInfinity, double.infinity, 'trailing 0', 60),
          (-315, -320, double.infinity, 'leading 7', 65),
        ]) {
      if (offset != null) {
        controller.jumpTo(offset);
        await tester.pump();
      }
      expect(controller.offset, offset ?? 0);
      expect(controller.position.minScrollExtent, min);
      expect(controller.position.maxScrollExtent, max);
      final tile = find.byKey(ValueKey(key));
      expect(tester.getRect(tile), Rect.fromLTWH(x, 0, 40, 200));
      expect(tile.hitTestable(), findsOneWidget);
      final render =
          boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final pixels = await tester.runAsync(() async {
        final image = await render.toImage();
        try {
          expect((image.width, image.height), (100, 200));
          return await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          );
        } finally {
          image.dispose();
        }
      });
      final data = pixels!;
      for (var y = 0; y < 200; y++) {
        for (var x = 0; x < 100; x++) {
          final logical = 100 - (x + 0.5) + (offset ?? 0);
          final color =
              colors[logical < 0 ? 0 : 1][(logical.abs() / 40).floor() % 2];
          final argb = color.toARGB32();
          final expected = ((argb & 0xffffff) << 8) | 0xff;
          final actual = data.getUint32((y * 100 + x) * 4);
          if (actual != expected) {
            fail(
              'offset $offset at ($x, $y): ${actual.toRadixString(16)} != ${expected.toRadixString(16)}',
            );
          }
        }
      }
    }
    expect(left.where((index) => index == 8), hasLength(2));
    expect(right.where((index) => index == 5), hasLength(1));
  });
}
