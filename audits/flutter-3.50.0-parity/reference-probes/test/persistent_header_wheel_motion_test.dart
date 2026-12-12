import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Header extends SliverPersistentHeaderDelegate {
  @override
  double get maxExtent => 56;
  @override
  double get minExtent => 56;
  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) => const SizedBox(height: 56, child: Text('Test Title'));
  @override
  bool shouldRebuild(covariant _Header oldDelegate) => false;
}

void main() {
  testWidgets(
    'wheel samples and floating header paint expose their own coordinates',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final key = GlobalKey();
      await tester.pumpWidget(
        TestWidgetsApp(
          home: CustomScrollView(
            controller: controller,
            slivers: [
              SliverPersistentHeader(
                key: key,
                delegate: _Header(),
                floating: true,
              ),
              SliverFixedExtentList(
                itemExtent: 50,
                delegate: SliverChildBuilderDelegate(
                  (_, index) => Text('Item $index'),
                  childCount: 30,
                ),
              ),
            ],
          ),
        ),
      );
      final pointer = TestPointer(1, ui.PointerDeviceKind.mouse);
      pointer.hover(tester.getCenter(find.text('Item 5')));
      for (final (delta, pixels, paint, firstRowVisible) in [
        (300.0, 300.0, 0.0, false),
        (-50.0, 250.0, 50.0, false),
        (-250.0, 0.0, 56.0, true),
      ]) {
        await tester.sendEventToBinding(pointer.scroll(Offset(0, delta)));
        await tester.pump();
        final sliver = key.currentContext!.findRenderObject()! as RenderSliver;
        expect(controller.offset, pixels);
        expect(controller.position.userScrollDirection, ScrollDirection.idle);
        expect(sliver.geometry!.paintExtent, paint);
        expect(
          find.text('Item 1'),
          firstRowVisible ? findsOneWidget : findsNothing,
        );
      }
    },
  );
}
