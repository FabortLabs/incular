import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Pattern extends SliverGridLayout {
  const _Pattern();

  @override
  int getMinChildIndexForScrollOffset(double scrollOffset) =>
      scrollOffset ~/ 100;

  @override
  int getMaxChildIndexForScrollOffset(double scrollOffset) =>
      math.max(0, (scrollOffset / 100).ceil() - 1);

  @override
  SliverGridGeometry getGeometryForChildIndex(int index) => SliverGridGeometry(
    scrollOffset: index * 100.0,
    crossAxisOffset: index.isEven ? 20 : 350,
    mainAxisExtent: 100,
    crossAxisExtent: 200,
  );

  @override
  double computeMaxScrollOffset(int childCount) => childCount * 100.0;
}

class _PatternDelegate extends SliverGridDelegate {
  const _PatternDelegate();

  @override
  SliverGridLayout getLayout(SliverConstraints constraints) => const _Pattern();

  @override
  bool shouldRelayout(_PatternDelegate oldDelegate) => false;
}

void main() {
  for (final count in <int?>[null, 42]) {
    testWidgets('Arbitrary tile geometry stays lazy, count=$count', (
      WidgetTester tester,
    ) async {
      final calls = <int>[];
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final sliver = SliverGrid(
        gridDelegate: const _PatternDelegate(),
        delegate: SliverChildBuilderDelegate((BuildContext context, int i) {
          calls.add(i);
          return i < (count == null ? 12 : 4)
              ? SizedBox(key: ValueKey<int>(i), height: 300)
              : null;
        }, childCount: count),
      );
      expect(calls, isEmpty);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            controller: controller,
            slivers: <Widget>[sliver],
          ),
        ),
      );
      final second = find.byKey(const ValueKey<int>(1));
      expect(tester.getRect(second), const Rect.fromLTWH(350, 100, 200, 100));
      if (count == null) {
        expect(calls, List<int>.generate(9, (int i) => i));
        expect(controller.position.maxScrollExtent, double.infinity);
        controller.jumpTo(600);
        await tester.pumpAndSettle();
        expect(calls, List<int>.generate(13, (int i) => i));
        expect(controller.position.maxScrollExtent, 600);
      } else {
        expect(calls, <int>[0, 1, 2, 3, 4]);
        expect(controller.position.maxScrollExtent, 0);
      }
    });
  }
}
