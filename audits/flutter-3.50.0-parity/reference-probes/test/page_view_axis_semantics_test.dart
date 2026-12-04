import 'dart:typed_data';
import 'dart:ui' show SemanticsAction;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (
        double fraction,
        bool snap,
        double initial,
        double settled,
        double page,
      )
      in [
        (1.0, true, 240.0, 360.0, 3.0),
        (1.0, false, 240.0, 336.0, 2.8),
        (.75, true, 180.0, 270.0, 3.0),
        (1.25, true, 315.0, 465.0, 3.0),
        (2.0, true, 540.0, 540.0, 2.0),
        (2.0, false, 540.0, 636.0, 2.4),
      ]) {
    testWidgets(
      'Page semantics follow the axis and settle at fraction $fraction, snapping: $snap',
      (tester) async {
        final handle = tester.ensureSemantics();
        try {
          final controller = PageController(
            initialPage: 2,
            viewportFraction: fraction,
          );
          final changes = <int>[];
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
                    onPageChanged: changes.add,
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
          final SemanticsNode horizontal = withAction(
            SemanticsAction.scrollLeft,
          ).single;
          expect(
            horizontal.getSemanticsData().hasAction(
              SemanticsAction.scrollRight,
            ),
            isTrue,
          );
          expect(withAction(SemanticsAction.scrollUp), isEmpty);
          expect(controller.offset, initial);

          await mount(Axis.vertical);
          final SemanticsNode vertical = withAction(SemanticsAction.scrollUp)
              .single;
          expect(vertical.id, horizontal.id);
          expect(
            vertical.getSemanticsData().hasAction(SemanticsAction.scrollDown),
            isTrue,
          );
          expect(withAction(SemanticsAction.scrollLeft), isEmpty);
          expect(controller.offset, initial);
          owner().performAction(horizontal.id, SemanticsAction.scrollLeft);
          await tester.pumpAndSettle();
          expect(controller.offset, initial);
          owner().performAction(vertical.id, SemanticsAction.scrollUp);
          await tester.pumpAndSettle();
          expect(controller.page, closeTo(page, .00001));
          expect(controller.offset, settled);
          expect(changes, snap && fraction == 2 ? [3, 2] : [3]);
        } finally {
          handle.dispose();
        }
      },
    );
  }

  testWidgets(
    'An absolute accessibility page offset settles only when configured',
    (tester) async {
      final handle = tester.ensureSemantics();
      try {
        for (final bool snap in [true, false]) {
          final controller = PageController(initialPage: 2);
          addTearDown(controller.dispose);
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Align(
                alignment: Alignment.topLeft,
                child: SizedBox.square(
                  dimension: 120,
                  child: PageView(
                    key: ValueKey(snap),
                    controller: controller,
                    scrollDirection: Axis.vertical,
                    pageSnapping: snap,
                    allowImplicitScrolling: true,
                    children: List.generate(6, (_) => const SizedBox.expand()),
                  ),
                ),
              ),
            ),
          );
          final owner =
              tester.binding.renderViews.single.owner!.semanticsOwner!;
          SemanticsNode? scroll;
          bool collect(SemanticsNode node) {
            if (node.getSemanticsData().hasAction(
              SemanticsAction.scrollToOffset,
            )) {
              expect(scroll, isNull);
              scroll = node;
            }
            node.visitChildren(collect);
            return true;
          }

          collect(owner.rootSemanticsNode!);
          expect(controller.offset, 240);
          owner.performAction(
            scroll!.id,
            SemanticsAction.scrollToOffset,
            Float64List.fromList([199, 96]),
          );
          await tester.pumpAndSettle();
          expect(controller.offset, snap ? 120 : 96);
          expect(controller.page, closeTo(snap ? 1 : .8, .00001));
        }
      } finally {
        handle.dispose();
      }
    },
  );
}
