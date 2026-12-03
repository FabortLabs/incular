import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Iterable<SemanticsNode> walk(SemanticsNode root) sync* {
  yield root;
  final children = <SemanticsNode>[];
  root.visitChildren((child) {
    children.add(child);
    return true;
  });
  for (final child in children) {
    yield* walk(child);
  }
}

void main() {
  testWidgets('lazy sliver before center has its own open leading range', (
    WidgetTester tester,
  ) async {
    const center = ValueKey('center');
    const distant = ValueKey(7);
    final semantics = tester.ensureSemantics();
    final scroll = ScrollController();
    addTearDown(scroll.dispose);

    try {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 200,
              height: 100,
              child: CustomScrollView(
                controller: scroll,
                center: center,
                cacheExtent: 20,
                slivers: [
                  SliverFixedExtentList.builder(
                    itemExtent: 40,
                    itemBuilder: (context, index) =>
                        index < 8 ? SizedBox(key: ValueKey(index)) : null,
                  ),
                  const SliverToBoxAdapter(
                    key: center,
                    child: SizedBox(height: 160),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      SemanticsNode scrollNode() =>
          walk(tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!)
              .singleWhere(
                (node) => node.hasFlag(ui.SemanticsFlag.hasImplicitScrolling),
              );
      final semanticId = scrollNode().id;
      void expectScrollSemantics(
        double minimum,
        double position,
        bool up,
        bool down,
      ) {
        expect(scrollNode().id, semanticId);
        final data = scrollNode().getSemanticsData();
        expect(data.scrollExtentMin, minimum);
        expect(data.scrollExtentMax, 60);
        expect(data.scrollPosition, position);
        expect(data.hasAction(ui.SemanticsAction.scrollToOffset), isTrue);
        expect(data.hasAction(ui.SemanticsAction.scrollUp), up);
        expect(data.hasAction(ui.SemanticsAction.scrollDown), down);
      }

      expect(scroll.position.minScrollExtent, double.negativeInfinity);
      expectScrollSemantics(double.negativeInfinity, 0, true, true);
      expect(scroll.position.maxScrollExtent, 60);
      expect(scroll.offset, 0);

      void semanticJump(double offset) {
        tester.binding.pipelineOwner.semanticsOwner!.performAction(
          semanticId,
          ui.SemanticsAction.scrollToOffset,
          Float64List.fromList([999, offset]),
        );
      }

      semanticJump(-315);
      await tester.pump();
      expect(scroll.position.minScrollExtent, -320);
      expect(scroll.position.maxScrollExtent, 60);
      expect(scroll.offset, -315);
      expectScrollSemantics(double.negativeInfinity, -315, true, true);
      await tester.pump();
      expectScrollSemantics(-320, -315, true, true);
      expect(
        tester.getRect(find.byKey(distant)),
        const Rect.fromLTWH(0, -5, 200, 40),
      );
      semanticJump(-320);
      await tester.pump();
      expectScrollSemantics(-320, -320, true, false);
    } finally {
      semantics.dispose();
    }
  });
}
