import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Stretch extends SliverPersistentHeaderDelegate {
  _Stretch(this.box, this.stretchConfiguration);

  final Widget box;
  @override
  final OverScrollHeaderStretchConfiguration stretchConfiguration;

  @override
  double get maxExtent => 200;
  @override
  double get minExtent => 100;

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) => box;

  @override
  bool shouldRebuild(covariant _Stretch old) => false;
}

void main() {
  for (final pinned in [false, true]) {
    testWidgets(
      'replacing stretch threshold changes real overscroll callback, pinned=$pinned',
      (tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        final box = SizedBox.expand(key: GlobalKey());
        var low = 0;
        var high = 0;
        Widget scene(double threshold, Future<void> Function() callback) =>
            Directionality(
              textDirection: TextDirection.ltr,
              child: CustomScrollView(
                controller: controller,
                physics: const BouncingScrollPhysics(),
                slivers: [
                  SliverPersistentHeader(
                    pinned: pinned,
                    delegate: _Stretch(
                      box,
                      OverScrollHeaderStretchConfiguration(
                        stretchTriggerOffset: threshold,
                        onStretchTrigger: callback,
                      ),
                    ),
                  ),
                  const SliverToBoxAdapter(child: SizedBox(height: 900)),
                ],
              ),
            );
        Future<void> sample(double pixels, double height) async {
          controller.jumpTo(pixels);
          await tester.pump();
          expect(tester.getSize(find.byWidget(box)).height, height);
        }

        await tester.pumpWidget(
          scene(10, () async {
            low++;
          }),
        );
        final render = tester.renderObject(find.byWidget(box));
        await sample(-15, 215);
        expect(low, 1);
        await sample(0, 200);
        await tester.pumpWidget(
          scene(20, () async {
            high++;
          }),
        );
        expect(tester.renderObject(find.byWidget(box)), same(render));
        await sample(-15, 215);
        expect((low, high), (1, 0));
        await sample(-25, 225);
        expect((low, high), (1, 1));
      },
    );
  }
}
