import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

List<SemanticsNode> _children(SemanticsNode node) {
  final children = <SemanticsNode>[];
  node.visitChildren((child) {
    children.add(child);
    return true;
  });
  return children;
}

void main() {
  testWidgets('A blank indexed row preserves the horizontal scroll owner', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final controller = ScrollController();
    addTearDown(controller.dispose);
    try {
      Widget scene(int count) => Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            height: 200,
            child: ListView(
              scrollDirection: Axis.horizontal,
              itemExtent: 100,
              controller: controller,
              children: [
                const SizedBox(height: 100),
                for (var index = 1; index < count; index++)
                  SizedBox(height: 100, child: Text('item $index')),
              ],
            ),
          ),
        ),
      );
      SemanticsNode owner() {
        final root = tester.getSemantics(find.byType(Scrollable));
        expect(
          root.getSemanticsData().hasFlag(SemanticsFlag.hasImplicitScrolling),
          isFalse,
        );
        final viewport = _children(root).single;
        expect(
          viewport.getSemanticsData().hasFlag(
            SemanticsFlag.hasImplicitScrolling,
          ),
          isFalse,
        );
        return _children(viewport).single;
      }

      await tester.pumpWidget(scene(1));
      await tester.pumpAndSettle();
      final original = owner().id;
      final start = owner().getSemanticsData();
      expect(start.hasFlag(SemanticsFlag.hasImplicitScrolling), isTrue);
      expect(start.hasAction(SemanticsAction.scrollLeft), isFalse);
      expect(start.hasAction(SemanticsAction.scrollRight), isFalse);
      expect(start.scrollChildCount, 1);
      expect(start.scrollIndex, 0);
      final item = _children(owner()).single;
      expect(item.getSemanticsData().label, isEmpty);
      expect(item.rect.size, const Size(100, 200));

      await tester.pumpWidget(scene(12));
      await tester.pumpAndSettle();
      expect(owner().id, original);
      final longer = owner().getSemanticsData();
      expect(longer.scrollIndex, 0);
      expect(longer.hasAction(SemanticsAction.scrollLeft), isTrue);
      expect(longer.hasAction(SemanticsAction.scrollRight), isFalse);

      controller.jumpTo(400);
      await tester.pumpAndSettle();
      expect(owner().id, original);
      final end = owner().getSemanticsData();
      expect(end.scrollPosition, 400);
      expect(end.scrollIndex, 4);
      expect(end.hasAction(SemanticsAction.scrollLeft), isFalse);
      expect(end.hasAction(SemanticsAction.scrollRight), isTrue);
    } finally {
      handle.dispose();
    }
  });
}
