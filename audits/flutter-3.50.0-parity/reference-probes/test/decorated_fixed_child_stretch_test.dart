import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _FixedHeader extends SliverPersistentHeaderDelegate {
  @override
  final stretchConfiguration = OverScrollHeaderStretchConfiguration();

  @override
  double get maxExtent => 200;

  @override
  double get minExtent => 0;

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) => const SizedBox(key: Key('fixed child'), height: 200);

  @override
  bool shouldRebuild(_FixedHeader oldDelegate) => false;
}

void main() {
  testWidgets('The stretched decoration can outgrow a fixed child', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    const border = Key('outline');
    const black = Color(0xff000000);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 300,
            height: 500,
            child: CustomScrollView(
              controller: controller,
              physics: const BouncingScrollPhysics(),
              slivers: [
                DecoratedSliver(
                  key: border,
                  decoration: BoxDecoration(
                    border: Border.all(
                      strokeAlign: BorderSide.strokeAlignCenter,
                    ),
                  ),
                  sliver: SliverPersistentHeader(
                    pinned: true,
                    delegate: _FixedHeader(),
                  ),
                ),
                const SliverToBoxAdapter(child: SizedBox(height: 1000)),
              ],
            ),
          ),
        ),
      ),
    );
    final range = controller.position.maxScrollExtent;
    for (final (offset, extent) in [
      (0.0, 200.0),
      (-25.0, 225.0),
      (0.0, 200.0),
    ]) {
      controller.jumpTo(offset);
      await tester.pump();
      expect(
        tester.getSize(find.byKey(const Key('fixed child'))),
        const Size(300, 200),
      );
      expect(controller.position.maxScrollExtent, range);
      expect(
        find.byKey(border),
        paints..rect(
          rect: Rect.fromLTWH(0, 0, 300, extent),
          color: black,
          style: PaintingStyle.stroke,
          strokeWidth: 1,
        ),
      );
    }
  });
}
