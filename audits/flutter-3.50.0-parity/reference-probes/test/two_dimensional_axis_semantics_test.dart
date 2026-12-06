import 'dart:typed_data';
import 'dart:ui' show SemanticsAction;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'two-dimensional scroll semantics expose each axis without hiding cell content',
    (WidgetTester tester) async {
      final horizontal = ScrollController();
      final vertical = ScrollController();
      addTearDown(horizontal.dispose);
      addTearDown(vertical.dispose);

      Future<void> build(bool exclude) async {
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(size: Size(800, 600)),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: TwoDimensionalScrollable(
                excludeFromSemantics: exclude,
                horizontalDetails: ScrollableDetails.horizontal(
                  controller: horizontal,
                ),
                verticalDetails: ScrollableDetails.vertical(
                  controller: vertical,
                ),
                viewportBuilder: (context, verticalOffset, horizontalOffset) =>
                    LayoutBuilder(
                      builder: (context, constraints) {
                        horizontalOffset.applyViewportDimension(
                          constraints.maxWidth,
                        );
                        verticalOffset.applyViewportDimension(
                          constraints.maxHeight,
                        );
                        horizontalOffset.applyContentDimensions(0, 400);
                        verticalOffset.applyContentDimensions(0, 600);
                        return Semantics(
                          container: true,
                          label: 'Cell label',
                          child: const SizedBox.expand(),
                        );
                      },
                    ),
              ),
            ),
          ),
        );
        await tester.pump();
      }

      List<SemanticsNode> nodes() {
        final result = <SemanticsNode>[];
        bool collect(SemanticsNode node) {
          result.add(node);
          node.visitChildren(collect);
          return true;
        }

        collect(
          tester
              .binding
              .renderViews
              .single
              .owner!
              .semanticsOwner!
              .rootSemanticsNode!,
        );
        return result;
      }

      List<SemanticsNode> supports(SemanticsAction action) => nodes()
          .where((node) => node.getSemanticsData().hasAction(action))
          .toList();

      await build(false);
      final horizontalNode = supports(SemanticsAction.scrollLeft).single;
      final verticalNode = supports(SemanticsAction.scrollUp).single;
      expect(horizontalNode.id, isNot(verticalNode.id));
      expect(horizontalNode.getSemanticsData().scrollExtentMax, 400);
      expect(verticalNode.getSemanticsData().scrollExtentMax, 600);
      expect(nodes().where((node) => node.label == 'Cell label'), hasLength(1));

      final owner = tester.binding.renderViews.single.owner!.semanticsOwner!;
      owner.performAction(horizontalNode.id, SemanticsAction.scrollLeft);
      await tester.pumpAndSettle();
      expect((horizontal.offset, vertical.offset), (400.0, 0.0));
      owner.performAction(verticalNode.id, SemanticsAction.scrollUp);
      await tester.pumpAndSettle();
      expect(horizontal.offset, 400);
      expect(vertical.offset, closeTo(480, 0.001));
      vertical.jumpTo(0);
      await tester.pump();
      owner.performAction(
        horizontalNode.id,
        SemanticsAction.scrollToOffset,
        Float64List.fromList([20, 100]),
      );
      await tester.pump();
      expect((horizontal.offset, vertical.offset), (20.0, 0.0));
      owner.performAction(
        verticalNode.id,
        SemanticsAction.scrollToOffset,
        Float64List.fromList([150, 30]),
      );
      await tester.pump();
      expect((horizontal.offset, vertical.offset), (20.0, 30.0));

      await build(true);
      expect(supports(SemanticsAction.scrollLeft), isEmpty);
      expect(supports(SemanticsAction.scrollUp), isEmpty);
      expect(nodes().where((node) => node.label == 'Cell label'), hasLength(1));
      await build(false);
      expect(
        supports(SemanticsAction.scrollLeft).single
            .getSemanticsData()
            .scrollPosition,
        20,
      );
      expect(
        supports(SemanticsAction.scrollUp).single
            .getSemanticsData()
            .scrollPosition,
        30,
      );
    },
  );
}
