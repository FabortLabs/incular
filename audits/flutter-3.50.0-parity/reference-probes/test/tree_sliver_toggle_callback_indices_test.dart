import 'package:flutter/animation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a toggle callback sees the old active indices and new expansion flag',
    (WidgetTester tester) async {
      final child = TreeSliverNode('child');
      final parent = TreeSliverNode('parent', children: [child]);
      final later = TreeSliverNode('later');
      final controller = TreeSliverController();
      final calls = <(bool, int?, int?)>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            slivers: [
              TreeSliver<String>(
                tree: [parent, later],
                controller: controller,
                toggleAnimationStyle: AnimationStyle.noAnimation,
                onNodeToggle: (node) => calls.add((
                  node.isExpanded,
                  controller.getActiveIndexFor(child),
                  controller.getActiveIndexFor(later),
                )),
              ),
            ],
          ),
        ),
      );
      final disclosure = find.byType(Icon);
      expect(disclosure, findsOneWidget);
      await tester.tap(disclosure);
      expect(calls, [(true, null, 1)]);
      expect(controller.getActiveIndexFor(child), 1);
      expect(controller.getActiveIndexFor(later), 2);
      await tester.pump();
      expect(find.text('child'), findsOneWidget);

      await tester.tap(disclosure);
      expect(calls, [(true, null, 1), (false, 1, 2)]);
      expect(controller.getActiveIndexFor(child), isNull);
      expect(controller.getActiveIndexFor(later), 1);
      await tester.pump();
      expect(find.text('child'), findsNothing);
    },
  );
}
