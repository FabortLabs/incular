import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Explicit cross axis reorders real grid tiles in both raw viewports',
    (tester) async {
      final seen = <int>[];
      for (final shrink in [false, true]) {
        final offset = ViewportOffset.fixed(0);
        Widget scene(AxisDirection? cross) {
          final grid = SliverGrid(
            delegate: SliverChildListDelegate.fixed([
              for (var index = 0; index < 4; index++)
                GestureDetector(
                  key: ValueKey(index),
                  behavior: HitTestBehavior.opaque,
                  onTap: () => seen.add(index),
                ),
            ]),
            gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: 3,
              mainAxisExtent: 40,
            ),
          );
          final Widget viewport = shrink
              ? ShrinkWrappingViewport(
                  axisDirection: AxisDirection.right,
                  crossAxisDirection: cross,
                  offset: offset,
                  slivers: [grid],
                )
              : Viewport(
                  axisDirection: AxisDirection.right,
                  crossAxisDirection: cross,
                  offset: offset,
                  slivers: [grid],
                );
          return Directionality(
            textDirection: TextDirection.rtl,
            child: Center(
              child: SizedBox(width: 300, height: 120, child: viewport),
            ),
          );
        }

        seen.clear();
        await tester.pumpWidget(scene(null));
        final tile0 = find.byKey(const ValueKey(0));
        final tile2 = find.byKey(const ValueKey(2));
        final tile3 = find.byKey(const ValueKey(3));
        final tile0Element = tester.element(tile0);
        expect(tester.getRect(tile0), const Rect.fromLTWH(250, 240, 40, 40));
        expect(tester.getRect(tile2), const Rect.fromLTWH(250, 320, 40, 40));
        expect(tester.getRect(tile3), const Rect.fromLTWH(290, 240, 40, 40));
        await tester.tapAt(const Offset(270, 260));
        expect(seen, [0]);

        await tester.pumpWidget(scene(AxisDirection.up));
        expect(tester.element(tile0), same(tile0Element));
        expect(tester.getRect(tile0), const Rect.fromLTWH(250, 320, 40, 40));
        expect(tester.getRect(tile2), const Rect.fromLTWH(250, 240, 40, 40));
        expect(tester.getRect(tile3), const Rect.fromLTWH(290, 320, 40, 40));
        await tester.tapAt(const Offset(270, 260));
        expect(seen, [0, 2]);
        await tester.pumpWidget(const SizedBox());
      }
    },
  );
}
