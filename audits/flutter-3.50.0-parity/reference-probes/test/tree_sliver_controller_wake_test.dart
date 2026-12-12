import 'package:flutter/animation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a nonanimated tree controller change wakes idle layout', (tester) async {
    final parent = TreeSliverNode('parent', children: [TreeSliverNode('child')]);
    final controller = TreeSliverController();
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          slivers: [
            TreeSliver<String>(
              tree: [parent],
              controller: controller,
              toggleAnimationStyle: AnimationStyle.noAnimation,
              treeNodeBuilder: (_, node, _) =>
                  SizedBox(key: ValueKey<String>(node.content.toString())),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    final child = find.byKey(const ValueKey<String>('child'));
    expect(child, findsNothing);
    expect(tester.binding.hasScheduledFrame, isFalse);

    controller.expandNode(parent);
    expect(tester.binding.hasScheduledFrame, isTrue);
    expect(child, findsNothing);
    await tester.pump();
    expect(tester.getTopLeft(child).dy, 40);
    await tester.pumpAndSettle();
    expect(tester.binding.hasScheduledFrame, isFalse);

    controller.expandNode(parent);
    expect(tester.binding.hasScheduledFrame, isFalse);
    controller.collapseAll();
    expect(tester.binding.hasScheduledFrame, isTrue);
    await tester.pump();
    expect(child, findsNothing);
  });
}
