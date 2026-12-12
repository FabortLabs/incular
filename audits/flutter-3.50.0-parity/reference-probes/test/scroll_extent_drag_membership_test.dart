import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final always in [false, true]) {
    testWidgets(
      'An existing contact respects its initial drag eligibility: always=$always',
      (tester) async {
        final count = ValueNotifier<int>(1);
        final controller = ScrollController();
        addTearDown(count.dispose);
        addTearDown(controller.dispose);
        const list = ValueKey('retained-list');
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Center(
              child: SizedBox(
                width: 200,
                height: 100,
                child: ValueListenableBuilder(
                  valueListenable: count,
                  builder: (context, items, child) => ListView.builder(
                    key: list,
                    controller: controller,
                    physics: always
                        ? const AlwaysScrollableScrollPhysics(
                            parent: ClampingScrollPhysics(),
                          )
                        : const ClampingScrollPhysics(),
                    dragStartBehavior: DragStartBehavior.down,
                    itemExtent: 40,
                    itemCount: items,
                    itemBuilder: (_, index) => SizedBox(key: ValueKey(index)),
                  ),
                ),
              ),
            ),
          ),
        );
        final element = tester.element(find.byKey(list));
        expect(controller.position.maxScrollExtent, 0);
        final position = controller.position;
        final point = tester.getCenter(find.byKey(list));

        final existing = await tester.startGesture(point);
        count.value = 8;
        await tester.pump();
        expect(tester.element(find.byKey(list)), same(element));
        expect(controller.position, same(position));
        expect(controller.position.maxScrollExtent, 220);
        await existing.moveBy(const Offset(0, -32));
        await tester.pump();
        expect(controller.offset, always ? 32 : 0);
        await existing.up();
        await tester.pumpAndSettle();
        controller.jumpTo(0);
        await tester.pump();

        final fresh = await tester.startGesture(point);
        await fresh.moveBy(const Offset(0, -32));
        await tester.pump();
        expect(controller.offset, 32);

        if (!always) {
          count.value = 1;
          await tester.pump();
          expect(controller.position.maxScrollExtent, 0);
          expect(controller.offset, 0);
          count.value = 8;
          await tester.pump();
          await fresh.moveBy(const Offset(0, -32));
          await tester.pump();
          expect(controller.offset, 0);
        }
        await fresh.up();
        await tester.pumpAndSettle();
      },
    );
  }

  testWidgets(
    'Withdrawing the scroll recognizer leaves a retained tap pending',
    (tester) async {
      var taps = 0;
      final count = ValueNotifier<int>(8);
      addTearDown(count.dispose);
      const row = ValueKey(0);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 200,
              height: 100,
              child: ValueListenableBuilder(
                valueListenable: count,
                builder: (_, items, _) => ListView.builder(
                  physics: const ClampingScrollPhysics(),
                  itemExtent: 40,
                  itemCount: items,
                  itemBuilder: (_, index) => GestureDetector(
                    key: ValueKey(index),
                    behavior: HitTestBehavior.opaque,
                    onTap: () => taps++,
                    child: const SizedBox.expand(),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final retained = tester.element(find.byKey(row));
      final pointer = await tester.startGesture(
        tester.getCenter(find.byKey(row)),
      );
      for (final items in [1, 8]) {
        count.value = items;
        await tester.pump();
        expect(tester.element(find.byKey(row)), same(retained));
      }
      await pointer.up();
      await tester.pump();
      expect(taps, 1);
    },
  );
}
