import 'dart:ui' show SemanticsAction;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A retained horizontal list updates its trailing arrow after pixel invalidation',
    (WidgetTester tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      const listKey = ValueKey<String>('retained palette list');

      Widget scene(TextDirection direction) => Directionality(
        textDirection: direction,
        child: Center(
          child: SizedBox(
            height: 50,
            child: ListView(
              key: listKey,
              controller: controller,
              itemExtent: 290,
              scrollDirection: Axis.horizontal,
              children: List<Widget>.generate(
                6,
                (int i) => SizedBox(key: ValueKey<int>(i), height: 50),
              ),
            ),
          ),
        ),
      );

      SemanticsNode? scrollNode(SemanticsNode root) {
        if (root.getSemanticsData().hasAction(SemanticsAction.scrollToOffset)) {
          return root;
        }
        SemanticsNode? match;
        root.visitChildren((SemanticsNode child) {
          match = scrollNode(child);
          return match == null;
        });
        return match;
      }

      double left(int row) => tester
          .getTopLeft(find.byKey(ValueKey<int>(row), skipOffstage: false))
          .dx;

      await tester.pumpWidget(scene(TextDirection.ltr));
      final owner = tester.binding.pipelineOwner.semanticsOwner!;
      final position = controller.position;
      final element = tester.element(find.byKey(listKey));
      position.jumpTo(940);
      await tester.pumpAndSettle();
      final ltr = scrollNode(owner.rootSemanticsNode!)!;
      expect(left(3), -70);
      expect(left(4), 220);
      expect(left(5), 510);
      expect(
        ltr.getSemanticsData().hasAction(SemanticsAction.scrollRight),
        isTrue,
      );
      expect(
        ltr.getSemanticsData().hasAction(SemanticsAction.scrollLeft),
        isFalse,
      );

      await tester.pumpWidget(scene(TextDirection.rtl));
      await tester.pumpAndSettle();
      expect(tester.element(find.byKey(listKey)), same(element));
      expect(controller.position, same(position));
      expect(position.pixels, 940);
      expect(left(3), 580);
      expect(left(4), 290);
      expect(left(5), 0);
      final rtl = scrollNode(owner.rootSemanticsNode!)!;
      expect(rtl.id, ltr.id);
      // The pinned baseline mirrors its retained render tree immediately,
      // but an axis-only update leaves the last action mask published.
      expect(
        rtl.getSemanticsData().hasAction(SemanticsAction.scrollRight),
        isTrue,
      );
      expect(
        rtl.getSemanticsData().hasAction(SemanticsAction.scrollLeft),
        isFalse,
      );
      owner.performAction(rtl.id, SemanticsAction.scrollRight);
      await tester.pumpAndSettle();
      expect(position.pixels, 940);

      // A real position change republishes the actions for the new axis.
      position.jumpTo(939);
      await tester.pumpAndSettle();
      position.jumpTo(940);
      await tester.pumpAndSettle();
      final invalidated = scrollNode(owner.rootSemanticsNode!)!;
      expect(invalidated.id, rtl.id);
      expect(
        invalidated.getSemanticsData().hasAction(SemanticsAction.scrollRight),
        isFalse,
      );
      expect(
        invalidated.getSemanticsData().hasAction(SemanticsAction.scrollLeft),
        isTrue,
      );
      owner.performAction(invalidated.id, SemanticsAction.scrollLeft);
      await tester.pumpAndSettle();
      expect(position.pixels, 300);
    },
  );
}
