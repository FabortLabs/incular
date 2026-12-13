import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A sliver clip uses both axes of an elliptical corner', (
    WidgetTester tester,
  ) async {
    var hits = 0;
    final boundary = GlobalKey();
    Widget build(Radius topLeft) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: RepaintBoundary(
          key: boundary,
          child: SizedBox(
            width: 300,
            height: 100,
            child: CustomScrollView(
              clipBehavior: Clip.none,
              slivers: <Widget>[
                SliverClipRRect(
                  borderRadius: BorderRadius.only(topLeft: topLeft),
                  sliver: SliverToBoxAdapter(
                    child: GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: () => hits++,
                      child: const ColoredBox(
                        color: Color(0xFF0000FF),
                        child: SizedBox(height: 100),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );

    const touches = <Offset>[Offset(15, 10), Offset(5, 3)];
    var expectedHits = 0;
    for (final bool elliptical in <bool>[true, false, true]) {
      await tester.pumpWidget(
        build(elliptical ? const Radius.elliptical(80, 20) : const Radius.circular(80)),
      );
      for (final point in touches) {
        await tester.tapAt(point);
      }
      expectedHits += elliptical ? 1 : 0;
      expect(hits, expectedHits);

      await tester.runAsync(() async {
        final object = tester.renderObject<RenderRepaintBoundary>(find.byKey(boundary));
        final image = await object.toImage();
        try {
          expect(image.width, 300);
          expect(image.height, 100);
          final data = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
          int pixel(int x, int y) => data.getUint32((300 * y + x) * 4);
          expect(pixel(15, 10), elliptical ? 0x0000FFFF : 0);
          expect(pixel(5, 3), 0);
          expect(pixel(150, 50), 0x0000FFFF);
        } finally {
          image.dispose();
        }
      });
    }
  });
}
