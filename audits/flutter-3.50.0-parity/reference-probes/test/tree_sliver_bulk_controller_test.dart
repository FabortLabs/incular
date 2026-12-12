import 'package:flutter/animation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final animated in [false, true]) {
    testWidgets('bulk expansion notifies active branches only (animated=$animated)', (
      tester,
    ) async {
      final c = TreeSliverNode('C', children: [TreeSliverNode('cl')]);
      final a = TreeSliverNode('A', children: [c]);
      final b = TreeSliverNode('B', children: [TreeSliverNode('bl')]);
      final controller = TreeSliverController();
      final events = <(Object?, bool, bool)>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            clipBehavior: Clip.none,
            slivers: [
              TreeSliver<String>(
                tree: [a, b],
                controller: controller,
                toggleAnimationStyle: animated ? null : AnimationStyle.noAnimation,
                onNodeToggle: (node) => events.add((node.content, node.isExpanded, c.isExpanded)),
                treeNodeBuilder: (_, _, _) => const ColoredBox(color: Color(0xffffffff)),
              ),
            ],
          ),
        ),
      );
      await tester.pumpAndSettle();
      controller.expandAll();
      expect(events, [('B', true, true), ('A', true, true)]);
      expect(controller.isActive(c), isTrue);

      if (animated) {
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 60));
        expect(
          find.byType(TreeSliver<String>),
          paints
            ..clipRect()
            ..clipRect(),
        );
      }
      await tester.pumpAndSettle();
      controller.expandAll();
      expect(events, hasLength(2));
      expect(tester.binding.hasScheduledFrame, isFalse);

      // With running collapse animations the child is still in the active
      // set after its parent starts collapsing.
      if (animated) {
        events.clear();
        controller.collapseAll();
        expect(events, [('B', false, true), ('A', false, true), ('C', false, false)]);
        expect(controller.isActive(c), isTrue);
        await tester.pumpAndSettle();
        expect(controller.isActive(c), isFalse);
      }
    });
  }
}
