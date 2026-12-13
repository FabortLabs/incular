import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Tree rows paint exact pixels beside a pin and after scrolling', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    const boundaryKey = ValueKey('capture');
    const rowKey = ValueKey('row');
    for (final pinned in [true, false]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: boundaryKey,
              child: SizedBox.square(
                dimension: 20,
                child: CustomScrollView(
                  controller: controller,
                  slivers: [
                    if (pinned)
                      const PinnedHeaderSliver(child: SizedBox(height: 10)),
                    TreeSliver<String>(
                      tree: [TreeSliverNode<String>('row')],
                      treeRowExtentBuilder: (_, _) => 10,
                      treeNodeBuilder: (_, _, _) => const ColoredBox(
                        key: rowKey,
                        color: Color(0xfff44336),
                      ),
                    ),
                    if (!pinned)
                      const SliverToBoxAdapter(child: SizedBox(height: 20)),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      if (!pinned) {
        controller.jumpTo(5);
        await tester.pumpAndSettle();
      }
      expect(
        tester.getTopLeft(find.byKey(rowKey)),
        Offset(0, pinned ? 10 : -5),
      );
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundaryKey),
      );
      final image = (await tester.runAsync(() => boundary.toImage()))!;
      expect((image.width, image.height), (20, 20));
      final rgba = (await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.rawStraightRgba),
      ))!;
      image.dispose();
      for (var y = 0; y < 20; y++) {
        final expected = (pinned ? y >= 10 : y < 5) ? 0xf44336ff : 0;
        for (var x = 0; x < 20; x++) {
          final pixel = rgba.getUint32((20 * y + x) * 4);
          if (pixel != expected) {
            fail('pinned=$pinned ($x,$y): got 0x${pixel.toRadixString(16)}');
          }
        }
      }
    }
  });

  testWidgets(
    'Tree content lookup prefers shallower nodes, then sibling order',
    (tester) async {
      final controller = TreeSliverController();
      final nested = TreeSliverNode<String>('same');
      final shallow = TreeSliverNode<String>('same');
      final later = TreeSliverNode<String>('same');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            slivers: [
              TreeSliver<String>(
                controller: controller,
                tree: [
                  TreeSliverNode<String>('parent', children: [nested]),
                  shallow,
                  later,
                ],
              ),
            ],
          ),
        ),
      );
      expect(controller.getNodeFor('same'), same(shallow));
      expect(controller.isActive(nested), isFalse);
      expect(nested.depth, isNull);
    },
  );

  testWidgets(
    'Collapsing tree children leave after the exact transition time',
    (tester) async {
      final controller = TreeSliverController();
      final leaf = TreeSliverNode<String>('leaf');
      final branch = TreeSliverNode<String>(
        'branch',
        expanded: true,
        children: [leaf],
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: CustomScrollView(
            slivers: [
              TreeSliver<String>(
                controller: controller,
                tree: [branch],
                toggleAnimationStyle: const AnimationStyle(
                  duration: Duration(milliseconds: 200),
                  curve: Curves.easeInOut,
                ),
              ),
            ],
          ),
        ),
      );
      expect(controller.isActive(leaf), isTrue);
      controller.toggleNode(branch);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
      expect(controller.isActive(leaf), isTrue);
      await tester.pump(const Duration(microseconds: 1));
      expect(controller.isActive(leaf), isFalse);
    },
  );
}
