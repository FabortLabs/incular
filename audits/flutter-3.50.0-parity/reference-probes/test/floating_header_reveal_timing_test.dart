import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _header = ValueKey('persistent header');

class _HeaderDelegate extends SliverPersistentHeaderDelegate {
  @override
  double get minExtent => 100;

  @override
  double get maxExtent => 300;

  @override
  TickerProvider get vsync => const TestVSync();

  @override
  PersistentHeaderShowOnScreenConfiguration get showOnScreenConfiguration =>
      const PersistentHeaderShowOnScreenConfiguration();

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) => const SizedBox.expand();

  @override
  bool shouldRebuild(covariant _HeaderDelegate oldDelegate) => false;
}

Future<ScrollController> _mount(WidgetTester tester, Axis axis) async {
  final controller = ScrollController(initialScrollOffset: 300);
  addTearDown(controller.dispose);
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: SizedBox.square(
          dimension: 400,
          child: CustomScrollView(
            controller: controller,
            scrollDirection: axis,
            dragStartBehavior: DragStartBehavior.down,
            slivers: List<Widget>.generate(
              20,
              (index) => index == 10
                  ? SliverPersistentHeader(
                      key: _header,
                      pinned: true,
                      floating: true,
                      delegate: _HeaderDelegate(),
                    )
                  : const SliverToBoxAdapter(
                      child: SizedBox.square(dimension: 300),
                    ),
            ),
          ),
        ),
      ),
    ),
  );
  controller.jumpTo(4500);
  await tester.pumpAndSettle();
  return controller;
}

double _extent(WidgetTester tester) => tester
    .renderObject<RenderSliver>(find.byKey(_header))
    .geometry!
    .paintExtent;

void main() {
  for (final axis in Axis.values) {
    testWidgets('far collapsed header reveal timing $axis', (tester) async {
      final position = await _mount(tester, axis);
      final header = tester.renderObject(find.byKey(_header));
      expect(_extent(tester), 100);
      header.showOnScreen(
        rect: const Rect.fromLTWH(0, 0, 150, 150),
        duration: const Duration(seconds: 3),
        curve: Curves.linear,
      );
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(_extent(tester), 100);
      header.showOnScreen(rect: const Rect.fromLTWH(0, 0, 300, 300));
      await tester.pump(const Duration(milliseconds: 1700));
      expect(_extent(tester), 100);
      await tester.pump(const Duration(milliseconds: 200));
      expect(_extent(tester), closeTo(105, 0.001));
      await tester.pump(const Duration(milliseconds: 100));
      expect(_extent(tester), 150);
      expect(position.offset, 4500);
    });

    testWidgets('held drag reveals after the collapsed span $axis', (
      tester,
    ) async {
      final position = await _mount(tester, axis);
      position.jumpTo(4475);
      await tester.pumpAndSettle();
      expect(_extent(tester), 100);
      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(CustomScrollView)),
      );
      Offset movement(double distance) =>
          axis == Axis.vertical ? Offset(0, distance) : Offset(distance, 0);
      await gesture.moveBy(movement(25));
      await tester.pump();
      expect(position.offset, 4450);
      expect(_extent(tester), 100);
      await gesture.moveBy(movement(100));
      await tester.pump();
      expect(position.offset, 4350);
      expect(_extent(tester), 125);
      await gesture.cancel();
      await tester.pumpAndSettle();
    });
  }
}
