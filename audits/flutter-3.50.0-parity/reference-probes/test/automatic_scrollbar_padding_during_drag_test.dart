import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final direction in [TextDirection.ltr, TextDirection.rtl]) {
    testWidgets('moving the track does not move a held thumb ($direction)', (
      tester,
    ) async {
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      Widget scene(EdgeInsets padding) => Directionality(
        textDirection: direction,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 96,
            height: 80,
            child: MediaQuery(
              data: MediaQueryData(size: const Size(96, 80), padding: padding),
              child: ScrollConfiguration(
                behavior: const ScrollBehavior(),
                child: CustomScrollView(
                  controller: scroll,
                  scrollDirection: Axis.horizontal,
                  slivers: const [
                    SliverToBoxAdapter(child: SizedBox(width: 480)),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      const initial = EdgeInsets.fromLTRB(8, 4, 12, 6);
      const shifted = EdgeInsets.fromLTRB(16, 4, 4, 6);
      await tester.pumpWidget(scene(initial));
      scroll.jumpTo(96);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      final reversed = direction == TextDirection.rtl;
      final sign = reversed ? -1.0 : 1.0;
      final drag = await tester.startGesture(
        Offset(reversed ? 60 : 30, 70),
        kind: ui.PointerDeviceKind.mouse,
      );
      await drag.moveBy(Offset(sign * 14.5, 0));
      await tester.pump();
      expect(scroll.offset, moreOrLessEquals(192, epsilon: 0.0001));
      // Move the track by eight pixels without changing its available travel.
      await tester.pumpWidget(scene(shifted));
      expect(scroll.offset, moreOrLessEquals(192, epsilon: 0.0001));
      await drag.moveBy(Offset(sign, 0));
      await tester.pump();
      expect(scroll.offset, moreOrLessEquals(192 + 384 / 58, epsilon: 0.0001));
      await drag.up();
      await tester.pump();
      expect(scroll.offset, moreOrLessEquals(192 + 384 / 58, epsilon: 0.0001));
    }, variant: const TargetPlatformVariant({TargetPlatform.linux}));
  }
}
