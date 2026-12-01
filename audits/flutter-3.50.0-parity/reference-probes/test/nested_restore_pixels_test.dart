import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Header extends SliverPersistentHeaderDelegate {
  @override
  double get minExtent => 56;
  @override
  double get maxExtent => 150;
  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) => const SizedBox.expand();
  @override
  bool shouldRebuild(covariant _Header oldDelegate) => false;
}

void main() {
  testWidgets(
    'nested restoration separately preserves outer and inner positions',
    (tester) async {
      await tester.pumpWidget(
        RootRestorationScope(
          restorationId: 'root',
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                height: 200,
                width: 50,
                child: NestedScrollView(
                  restorationId: 'outer',
                  headerSliverBuilder: (context, _) => [
                    SliverOverlapAbsorber(
                      handle: NestedScrollView.sliverOverlapAbsorberHandleFor(
                        context,
                      ),
                      sliver: SliverPersistentHeader(
                        pinned: true,
                        delegate: _Header(),
                      ),
                    ),
                  ],
                  body: ListView(
                    restorationId: 'inner',
                    scrollCacheExtent: const ScrollCacheExtent.pixels(0),
                    children: List<Widget>.generate(
                      50,
                      (index) =>
                          SizedBox(height: 50, child: Text('Tile $index')),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );

      void check(List<double> offsets, double paintExtent) {
        final positions = tester
            .stateList<ScrollableState>(find.byType(Scrollable))
            .map((state) => state.position.pixels)
            .toList();
        expect(positions, offsets);
        final header = tester.renderObject<RenderSliver>(
          find.byType(SliverPersistentHeader),
        );
        expect(header.geometry!.paintExtent, paintExtent);
      }

      check([0, 0], 150);
      await tester.drag(find.byType(NestedScrollView), const Offset(0, -500));
      await tester.pump();
      check([94, 406], 56);
      await tester.restartAndRestore();
      check([94, 406], 56);

      final saved = await tester.getRestorationData();
      await tester.drag(find.byType(NestedScrollView), const Offset(0, 600));
      await tester.pump();
      check([0, 0], 150);
      await tester.restoreFrom(saved);
      check([94, 406], 56);
    },
  );
}
