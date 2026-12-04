import 'dart:typed_data';

import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final bool snap in [false, true]) {
    testWidgets(
      'Wheel publishes live accessibility scroll actions, snapping: $snap',
      (tester) async {
        tester.view.devicePixelRatio = 3;
        tester.view.physicalSize = const Size(360, 360);
        addTearDown(tester.view.reset);
        final handle = tester.ensureSemantics();
        try {
          final FixedExtentScrollController controller =
              FixedExtentScrollController(initialItem: 2);
          addTearDown(controller.dispose);
          final selected = <int>[];
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Align(
                alignment: Alignment.topLeft,
                child: SizedBox.square(
                  dimension: 120,
                  child: ListWheelScrollView(
                    controller: controller,
                    itemExtent: 40,
                    physics: snap ? const FixedExtentScrollPhysics() : null,
                    onSelectedItemChanged: selected.add,
                    children: List.generate(
                      8,
                      (i) => Semantics(
                        label: 'item $i',
                        child: const SizedBox(width: 80),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          final SemanticsOwner owner =
              tester.binding.renderViews.single.owner!.semanticsOwner!;
          SemanticsNode withAction(SemanticsAction action) {
            final matches = <SemanticsNode>[];
            bool visit(SemanticsNode node) {
              if (node.getSemanticsData().hasAction(action)) {
                matches.add(node);
              }
              node.visitChildren(visit);
              return true;
            }

            visit(owner.rootSemanticsNode!);
            return matches.single;
          }

          final SemanticsNode wheel = withAction(SemanticsAction.scrollUp);
          final SemanticsData data = wheel.getSemanticsData();
          expect(data.hasAction(SemanticsAction.scrollDown), isTrue);
          expect(data.hasAction(SemanticsAction.scrollRight), isFalse);
          expect(data.scrollPosition, 80);
          expect(data.scrollExtentMin, 0);
          expect(data.scrollExtentMax, 280);
          owner.performAction(wheel.id, SemanticsAction.scrollUp);
          await tester.pumpAndSettle();
          expect(
            controller.offset,
            closeTo(snap ? 160 : 176, snap ? 1 / 3 : .00001),
          );
          expect(controller.selectedItem, 4);
          expect(selected, [4]);
          controller.jumpToItem(7);
          await tester.pumpAndSettle();
          expect(withAction(SemanticsAction.scrollDown).id, wheel.id);
          expect(wheel.getSemanticsData().scrollPosition, 280);
          expect(
            wheel.getSemanticsData().hasAction(SemanticsAction.scrollUp),
            isFalse,
          );
          owner.performAction(wheel.id, SemanticsAction.scrollUp);
          await tester.pumpAndSettle();
          expect(controller.offset, 280);
          owner.performAction(
            wheel.id,
            SemanticsAction.scrollToOffset,
            Float64List.fromList([199, 80]),
          );
          await tester.pumpAndSettle();
          expect(controller.offset, 80);
        } finally {
          handle.dispose();
        }
      },
    );
  }

  testWidgets(
    'A raw wheel viewport keeps its children but has no scroll actions',
    (tester) async {
      final handle = tester.ensureSemantics();
      try {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox.square(
                dimension: 120,
                child: ListWheelViewport(
                  offset: ViewportOffset.fixed(40),
                  itemExtent: 40,
                  childDelegate: ListWheelChildListDelegate(
                    children: List.generate(
                      5,
                      (i) => Semantics(
                        label: 'raw item $i',
                        child: const SizedBox(width: 80),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final labels = <String>[];
        bool visit(SemanticsNode node) {
          final data = node.getSemanticsData();
          expect(data.hasAction(SemanticsAction.scrollDown), isFalse);
          expect(data.hasAction(SemanticsAction.scrollUp), isFalse);
          labels.add(data.label);
          node.visitChildren(visit);
          return true;
        }

        visit(
          tester
              .binding
              .renderViews
              .single
              .owner!
              .semanticsOwner!
              .rootSemanticsNode!,
        );
        expect(labels.join(' '), contains('raw item 1'));
      } finally {
        handle.dispose();
      }
    },
  );
}
