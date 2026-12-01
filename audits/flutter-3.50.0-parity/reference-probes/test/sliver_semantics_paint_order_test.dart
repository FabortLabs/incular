import 'package:flutter/rendering.dart' show RenderViewport, SliverPaintOrder;
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Persistent header keeps its exclusion tag at every offset', (
    WidgetTester tester,
  ) async {
    final SemanticsHandle semantics = tester.ensureSemantics();
    final ScrollController controller = ScrollController();
    addTearDown(controller.dispose);
    const Key title = ValueKey<String>('header title');
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: controller,
          slivers: <Widget>[
            SliverPersistentHeader(pinned: true, delegate: _Header(title)),
            SliverList.list(
              children: List<Widget>.generate(30, (int index) {
                return SizedBox(height: 200, child: Text('Item $index'));
              }),
            ),
          ],
        ),
      ),
    );
    for (final double offset in <double>[0, 200, 100]) {
      controller.jumpTo(offset);
      await tester.pump();
      final SemanticsNode? group = tester
          .getSemantics(find.byKey(title))
          .parent;
      expect(group, isNotNull, reason: 'offset=$offset');
      expect(
        group!.isTagged(RenderViewport.excludeFromScrolling),
        isTrue,
        reason: 'offset=$offset',
      );
    }
    semantics.dispose();
  });

  testWidgets('Changing sliver paint order does not change reading order', (
    WidgetTester tester,
  ) async {
    final SemanticsHandle semantics = tester.ensureSemantics();
    for (final SliverPaintOrder order in <SliverPaintOrder>[
      SliverPaintOrder.firstIsTop,
      SliverPaintOrder.lastIsTop,
      SliverPaintOrder.firstIsTop,
    ]) {
      await tester.pumpWidget(
        Semantics(
          textDirection: TextDirection.ltr,
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: CustomScrollView(
              paintOrder: order,
              slivers: List<Widget>.generate(5, (int index) {
                return SliverToBoxAdapter(
                  child: SizedBox(height: 20, child: Text('Item $index')),
                );
              }),
            ),
          ),
        ),
      );
      final SemanticsNode pane = tester
          .getSemantics(find.text('Item 0'))
          .parent!;
      final List<String> reading = List<String>.generate(
        5,
        (int index) => 'Item $index',
      );
      expect(
        pane
            .debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder)
            .map((SemanticsNode node) => node.label),
        reading,
      );
      expect(
        pane
            .debugListChildrenInOrder(DebugSemanticsDumpOrder.inverseHitTest)
            .map((SemanticsNode node) => node.label),
        order == SliverPaintOrder.firstIsTop ? reading.reversed : reading,
      );
    }
    semantics.dispose();
  });
}

class _Header extends SliverPersistentHeaderDelegate {
  _Header(this.titleKey);

  final Key titleKey;

  @override
  double get minExtent => 56;

  @override
  double get maxExtent => 200;

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) {
    return SizedBox.expand(
      child: Align(
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          child: Semantics(
            key: titleKey,
            namesRoute: true,
            header: true,
            child: const Text('AppBar'),
          ),
        ),
      ),
    );
  }

  @override
  bool shouldRebuild(_Header oldDelegate) => titleKey != oldDelegate.titleKey;
}
