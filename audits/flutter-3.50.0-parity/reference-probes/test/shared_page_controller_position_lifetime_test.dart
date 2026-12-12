import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A shared PageController leaves the surviving position intact', (
    tester,
  ) async {
    final controller = PageController();
    addTearDown(controller.dispose);
    Widget branch(String name) => Expanded(
      key: ValueKey(name),
      child: PageView(
        controller: controller,
        children: [
          for (var i = 0; i < 3; i++)
            ColoredBox(
              key: ValueKey('$name/$i'),
              color: const Color(0xffffffff),
            ),
        ],
      ),
    );
    Widget scene(bool first) => Directionality(
      textDirection: TextDirection.ltr,
      child: Column(children: [if (first) branch('upper'), branch('lower')]),
    );
    await tester.pumpWidget(scene(true));
    final positions = controller.positions.toList(growable: false);
    expect(positions, hasLength(2));
    expect(positions.map((position) => position.pixels), [0, 0]);
    final width = tester.getSize(find.byKey(const ValueKey('lower/0'))).width;
    expect(width, 800);
    positions.last.jumpTo(width);
    await tester.pump();
    expect(positions.map((position) => position.pixels), [0, 800]);
    final survivingPage = tester.element(find.byKey(const ValueKey('lower/1')));
    await tester.pumpWidget(scene(false));
    expect(controller.position, same(positions.last));
    expect(
      tester.element(find.byKey(const ValueKey('lower/1'))),
      same(survivingPage),
    );
    expect(controller.page, 1);

    controller.jumpToPage(2);
    await tester.pump();
    expect(controller.page, 2);
    expect(find.byKey(const ValueKey('lower/2')), findsOneWidget);
    await tester.pumpWidget(scene(true));
    final restored = controller.positions.toList(growable: false);
    expect(restored, hasLength(2));
    expect(restored.first, same(positions.last));
    expect(restored.map((position) => position.pixels), [1600, 0]);
    expect(restored.last, isNot(same(positions.first)));
  });
}
