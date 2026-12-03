import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('both lazy ranges around a reversed horizontal center', (
    tester,
  ) async {
    const center = ValueKey('center');
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final left = <int>[];
    final right = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.rtl,
        child: Align(
          alignment: Alignment.topLeft,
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
                            color: const Color(0xffffffff),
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
                            color: const Color(0xffffffff),
                          )
                        : null;
                  },
                ),
              ],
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
    }
    expect(left.where((index) => index == 8), hasLength(2));
    expect(right.where((index) => index == 5), hasLength(1));
  });
}
