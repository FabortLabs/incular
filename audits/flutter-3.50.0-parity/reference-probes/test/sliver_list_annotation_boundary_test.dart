import 'dart:ui' show SemanticsRole;

import 'package:flutter/painting.dart' show MatrixUtils;
import 'package:flutter/semantics.dart'
    show DebugSemanticsDumpOrder, SemanticsNode;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget row(String label) => SizedBox(height: 40, child: Text(label));

Iterable<SemanticsNode> children(SemanticsNode node) =>
    node.debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder);

Iterable<SemanticsNode> walk(SemanticsNode node) sync* {
  yield node;
  for (final child in children(node)) {
    yield* walk(child);
  }
}

void main() {
  for (final explicit in [false, true]) {
    testWidgets('list annotation keeps child labels explicit=$explicit', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      try {
        for (final items in [
          ['a', 'b'],
          ['a', 'b', 'c'],
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: SizedBox(
                  width: 200,
                  height: 400,
                  child: CustomScrollView(
                    slivers: [
                      SliverToBoxAdapter(child: row('before')),
                      SliverSemantics(
                        explicitChildNodes: explicit,
                        role: SemanticsRole.list,
                        label: 'group',
                        sliver: SliverList.builder(
                          itemCount: items.length,
                          itemBuilder: (context, index) => row(items[index]),
                        ),
                      ),
                      SliverEnsureSemantics(
                        sliver: SliverToBoxAdapter(child: row('after')),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          );
          final root =
              tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!;
          final nodes = walk(root).toList();
          final group = nodes.singleWhere(
            (node) => node.getSemanticsData().role == SemanticsRole.list,
          );
          final groupLabel = explicit
              ? 'group'
              : ['group', ...items].join('\n');
          expect(group.getSemanticsData().label, groupLabel);
          final transform = group.transform;
          final rect = transform == null
              ? group.rect
              : MatrixUtils.transformRect(transform, group.rect);
          expect(rect.top, 40);
          expect(rect.height, 40 * items.length);
          expect(
            children(group).map((node) => node.getSemanticsData().label),
            explicit ? items : [],
          );
          final parent = nodes.singleWhere(
            (node) => children(node).contains(group),
          );
          expect(
            children(parent).map((node) => node.getSemanticsData().label),
            unorderedEquals(['before', groupLabel, 'after']),
          );
        }
      } finally {
        handle.dispose();
      }
    });
  }
}
