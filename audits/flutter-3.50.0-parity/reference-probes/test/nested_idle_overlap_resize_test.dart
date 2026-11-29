import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('idle obstruction resize updates an unchanged body on the next frame', (tester) async {
    final headerExtent = ValueNotifier<double>(56);
    addTearDown(headerExtent.dispose);
    final pinned = GlobalKey();
    final bodyKey = GlobalKey();
    final hits = <String>[];
    final body = Builder(
      builder: (context) => CustomScrollView(
        key: bodyKey,
        slivers: [
          SliverOverlapInjector(handle: NestedScrollView.sliverOverlapAbsorberHandleFor(context)),
          PinnedHeaderSliver(
            key: pinned,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => hits.add('inner'),
              child: const SizedBox(height: 56),
            ),
          ),
          SliverFixedExtentList.builder(
            itemExtent: 50,
            itemCount: 30,
            itemBuilder: (_, _) => const SizedBox.expand(),
          ),
        ],
      ),
    );
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: NestedScrollView(
          dragStartBehavior: DragStartBehavior.down,
          headerSliverBuilder: (context, _) => [
            SliverOverlapAbsorber(
              handle: NestedScrollView.sliverOverlapAbsorberHandleFor(context),
              sliver: ValueListenableBuilder<double>(
                valueListenable: headerExtent,
                builder: (_, height, _) => SliverPersistentHeader(
                  pinned: true,
                  delegate: _PinnedExtent(height, () => hits.add('outer')),
                ),
              ),
            ),
          ],
          body: body,
        ),
      ),
    );
    await tester.dragFrom(const Offset(400, 300), const Offset(0, -400));
    await tester.pumpAndSettle();
    final element = bodyKey.currentContext;
    SliverGeometry geometry() =>
        (pinned.currentContext!.findRenderObject()! as RenderSliver).geometry!;

    for (final (extent, expectedHit) in [(56.0, 'inner'), (80.0, 'outer'), (56.0, 'inner')]) {
      headerExtent.value = extent;
      await tester.pump();
      expect(bodyKey.currentContext, same(element));
      expect(geometry().paintOrigin, extent);
      expect(geometry().paintExtent, 56);
      await tester.tapAt(const Offset(400, 70));
      expect(hits.last, expectedHit);
    }
    expect(hits, ['inner', 'outer', 'inner']);
  });
}

class _PinnedExtent extends SliverPersistentHeaderDelegate {
  _PinnedExtent(this.maxExtent, this.onTap);

  @override
  final double maxExtent;
  final VoidCallback onTap;

  @override
  double get minExtent => maxExtent;

  @override
  Widget build(BuildContext context, double shrinkOffset, bool overlapsContent) =>
      GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: const SizedBox.expand(),
      );

  @override
  bool shouldRebuild(_PinnedExtent oldDelegate) => maxExtent != oldDelegate.maxExtent;
}
