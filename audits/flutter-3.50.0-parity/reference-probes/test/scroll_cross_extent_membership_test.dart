import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A pending perpendicular viewport survives an inner range retiring',
    (tester) async {
      final count = ValueNotifier<int>(8);
      final outer = ScrollController();
      final inner = ScrollController();
      addTearDown(count.dispose);
      addTearDown(outer.dispose);
      addTearDown(inner.dispose);
      const innerKey = ValueKey('inner');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 200,
              height: 120,
              child: SingleChildScrollView(
                controller: outer,
                scrollDirection: Axis.horizontal,
                dragStartBehavior: DragStartBehavior.down,
                physics: const ClampingScrollPhysics(),
                child: SizedBox(
                  width: 400,
                  height: 120,
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: SizedBox(
                      width: 200,
                      height: 120,
                      child: ValueListenableBuilder(
                        valueListenable: count,
                        builder: (_, items, _) => ListView.builder(
                          key: innerKey,
                          controller: inner,
                          dragStartBehavior: DragStartBehavior.down,
                          physics: const ClampingScrollPhysics(),
                          itemExtent: 40,
                          itemCount: items,
                          itemBuilder: (_, _) => const SizedBox.expand(),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final pointer = await tester.startGesture(
        tester.getCenter(find.byKey(innerKey)),
      );
      count.value = 1;
      await tester.pump();
      expect(inner.position.maxScrollExtent, 0);
      await pointer.moveBy(const Offset(0, -30));
      await tester.pump();
      expect((inner.offset, outer.offset), (0, 0));
      // The independent horizontal recognizer need not re-enrol to move.
      await pointer.moveBy(const Offset(-32, 0));
      await tester.pump();
      expect((inner.offset, outer.offset), (0, 32));
      await pointer.up();
      await tester.pumpAndSettle();
    },
  );
}
