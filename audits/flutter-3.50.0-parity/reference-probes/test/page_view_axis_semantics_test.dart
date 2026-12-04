import 'dart:ui' show SemanticsAction;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final bool snap in [true, false]) {
    testWidgets('Page semantics actions follow the axis, snapping: $snap', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      try {
        final controller = PageController(initialPage: 2);
        addTearDown(controller.dispose);
        Future<void> mount(Axis direction) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox.square(
                dimension: 120,
                child: PageView(
                  controller: controller,
                  scrollDirection: direction,
                  pageSnapping: snap,
                  children: List.generate(
                    6,
                    (i) => Semantics(
                      label: 'page $i',
                      child: const SizedBox.expand(),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        SemanticsOwner owner() =>
            tester.binding.renderViews.single.owner!.semanticsOwner!;
        List<SemanticsNode> withAction(SemanticsAction action) {
          final matches = <SemanticsNode>[];
          bool visit(SemanticsNode node) {
            if (node.getSemanticsData().hasAction(action)) {
              matches.add(node);
            }
            node.visitChildren(visit);
            return true;
          }

          visit(owner().rootSemanticsNode!);
          return matches;
        }

        await mount(Axis.horizontal);
        final SemanticsNode horizontal = withAction(SemanticsAction.scrollLeft)
            .single;
        expect(
          horizontal.getSemanticsData().hasAction(SemanticsAction.scrollRight),
          isTrue,
        );
        expect(withAction(SemanticsAction.scrollUp), isEmpty);
        expect(controller.offset, 240);

        await mount(Axis.vertical);
        final SemanticsNode vertical = withAction(SemanticsAction.scrollUp)
            .single;
        expect(vertical.id, horizontal.id);
        expect(
          vertical.getSemanticsData().hasAction(SemanticsAction.scrollDown),
          isTrue,
        );
        expect(withAction(SemanticsAction.scrollLeft), isEmpty);
        expect(controller.offset, 240);
        owner().performAction(horizontal.id, SemanticsAction.scrollLeft);
        await tester.pumpAndSettle();
        expect(controller.offset, 240);
        owner().performAction(vertical.id, SemanticsAction.scrollUp);
        await tester.pumpAndSettle();
        expect(controller.page, closeTo(snap ? 3 : 2.8, .00001));
        expect(controller.offset, snap ? 360 : 336);
      } finally {
        handle.dispose();
      }
    });
  }
}
