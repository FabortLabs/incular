import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Padded centered slivers receive independent constraint directions',
    (tester) async {
      const center = ValueKey('center');
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      final seen = <SliverConstraints?>[null, null];
      SliverLayoutBuilder build(int index, {Key? key}) => SliverLayoutBuilder(
        key: key,
        builder: (_, constraints) {
          seen[index] = constraints;
          return const SliverToBoxAdapter(child: SizedBox(height: 1000));
        },
      );

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.rtl,
          child: CustomScrollView(
            center: center,
            anchor: 0.5,
            controller: scroll,
            dragStartBehavior: DragStartBehavior.down,
            slivers: [
              SliverPadding(
                padding: const EdgeInsets.only(left: 11),
                sliver: build(0),
              ),
              build(1, key: center),
            ],
          ),
        ),
      );

      void check(ScrollDirection before, ScrollDirection after) {
        final a = seen[0]!;
        final b = seen[1]!;
        expect(a.axisDirection, AxisDirection.down);
        expect(a.crossAxisDirection, AxisDirection.left);
        expect(b.crossAxisDirection, AxisDirection.left);
        expect(a.growthDirection, GrowthDirection.reverse);
        expect(b.growthDirection, GrowthDirection.forward);
        expect(a.crossAxisExtent, 789);
        expect(b.crossAxisExtent, 800);
        expect(a.userScrollDirection, before);
        expect(b.userScrollDirection, after);
      }

      check(ScrollDirection.idle, ScrollDirection.idle);
      final gesture = await tester.startGesture(const Offset(400, 450));
      await gesture.moveBy(const Offset(0, -50));
      await tester.pump();
      expect(scroll.offset, 50);
      check(ScrollDirection.forward, ScrollDirection.reverse);

      await gesture.moveBy(const Offset(0, 35));
      await tester.pump();
      expect(scroll.offset, 15);
      check(ScrollDirection.reverse, ScrollDirection.forward);

      await gesture.cancel();
      scroll.jumpTo(20);
      await tester.pump();
      check(ScrollDirection.idle, ScrollDirection.idle);
    },
  );
}
