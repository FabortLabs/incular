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
            Float64List.fromList([199, 96]),
          );
          await tester.pumpAndSettle();
          expect(
            controller.offset,
            closeTo(snap ? 80 : 96, snap ? 1 / 3 : .00001),
          );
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

  testWidgets(
    'A looping wheel can be scrolled across zero in both directions',
    (tester) async {
      tester.view.devicePixelRatio = 3;
      tester.view.physicalSize = const Size(360, 360);
      addTearDown(tester.view.reset);
      final handle = tester.ensureSemantics();
      try {
        final controller = FixedExtentScrollController();
        final selected = <int>[];
        addTearDown(controller.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: ListWheelScrollView.useDelegate(
              controller: controller,
              physics: const FixedExtentScrollPhysics(),
              itemExtent: 40,
              onSelectedItemChanged: selected.add,
              childDelegate: ListWheelChildLoopingListDelegate(
                children: List.generate(
                  5,
                  (i) => Semantics(
                    label: 'loop item $i',
                    child: const SizedBox(width: 80),
                  ),
                ),
              ),
            ),
          ),
        );
        final owner = tester.binding.renderViews.single.owner!.semanticsOwner!;
        SemanticsNode? wheel;
        bool collect(SemanticsNode node) {
          if (node.getSemanticsData().hasAction(SemanticsAction.scrollDown)) {
            expect(wheel, isNull);
            wheel = node;
          }
          node.visitChildren(collect);
          return true;
        }

        collect(owner.rootSemanticsNode!);
        final data = wheel!.getSemanticsData();
        expect(data.scrollExtentMin, double.negativeInfinity);
        expect(data.scrollExtentMax, double.infinity);
        expect(data.hasAction(SemanticsAction.scrollUp), isTrue);
        expect(controller.offset, 0);

        owner.performAction(wheel!.id, SemanticsAction.scrollDown);
        await tester.pumpAndSettle();
        expect(controller.selectedItem, -2);
        expect(controller.offset, closeTo(-80, 1 / 3));
        expect(selected, [3]);
        owner.performAction(wheel!.id, SemanticsAction.scrollUp);
        await tester.pumpAndSettle();
        expect(controller.selectedItem, 0);
        expect(controller.offset, closeTo(0, 1 / 3));
        expect(selected, [3, 0]);
        expect(
          wheel!.getSemanticsData().hasAction(SemanticsAction.scrollUp),
          isTrue,
        );
        expect(
          wheel!.getSemanticsData().hasAction(SemanticsAction.scrollDown),
          isTrue,
        );
      } finally {
        handle.dispose();
      }
    },
  );

  testWidgets(
    'Changing wheel physics does not leave stale accessibility actions',
    (tester) async {
      final handle = tester.ensureSemantics();
      try {
        final controller = FixedExtentScrollController(initialItem: 2);
        addTearDown(controller.dispose);
        Future<void> mount(bool enabled) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox.square(
                dimension: 120,
                child: ListWheelScrollView(
                  controller: controller,
                  physics: enabled
                      ? const ClampingScrollPhysics()
                      : const NeverScrollableScrollPhysics(),
                  itemExtent: 40,
                  children: List.generate(
                    8,
                    (i) => Semantics(
                      label: 'wheel item $i',
                      child: const SizedBox(width: 80),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final owner = tester.binding.renderViews.single.owner!.semanticsOwner!;
        List<SemanticsNode> nodes() {
          final result = <SemanticsNode>[];
          bool visit(SemanticsNode node) {
            result.add(node);
            node.visitChildren(visit);
            return true;
          }

          visit(owner.rootSemanticsNode!);
          return result;
        }

        await mount(true);
        final id = nodes()
            .singleWhere(
              (node) =>
                  node.getSemanticsData().hasAction(SemanticsAction.scrollUp),
            )
            .id;
        await mount(false);
        final disabled = nodes()
            .singleWhere((node) => node.id == id)
            .getSemanticsData();
        expect(disabled.hasAction(SemanticsAction.scrollUp), isFalse);
        expect(disabled.hasAction(SemanticsAction.scrollDown), isFalse);
        owner.performAction(id, SemanticsAction.scrollUp);
        await tester.pumpAndSettle();
        expect(controller.offset, 80);
        controller.jumpToItem(3);
        await tester.pumpAndSettle();
        expect(controller.offset, 120);
        await mount(true);
        final enabled = nodes()
            .singleWhere((node) => node.id == id)
            .getSemanticsData();
        expect(enabled.hasAction(SemanticsAction.scrollUp), isTrue);
        expect(enabled.hasAction(SemanticsAction.scrollDown), isTrue);
        owner.performAction(id, SemanticsAction.scrollUp);
        await tester.pumpAndSettle();
        expect(controller.offset, 216);
      } finally {
        handle.dispose();
      }
    },
  );
}
