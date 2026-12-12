import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a drop recomputes live extents in their new slots', (tester) async {
    addTearDown(tester.view.reset);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(100, 180);
    final extents = [10.0, 20.0, 30.0, 40.0, 50.0];
    final calls = <(int, double)>[];
    final drops = <(int, int)>[];

    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xff000000),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, animation, secondaryAnimation) => builder(context),
          transitionDuration: Duration.zero,
        ),
        home: StatefulBuilder(
          builder: (context, setState) => ReorderableList(
            itemCount: extents.length,
            itemExtentBuilder: (int index, SliverLayoutDimensions dimensions) {
              final extent =
                  extents[index] + (dimensions.crossAxisExtent - 100) / 10;
              calls.add((index, extent));
              return extent;
            },
            itemBuilder: (context, index) => ReorderableDragStartListener(
              key: ValueKey(extents[index]),
              index: index,
              child: const SizedBox(
                height: 60,
                child: ColoredBox(color: Color(0xffff0000)),
              ),
            ),
            onReorderItem: (from, to) {
              drops.add((from, to));
              setState(() => extents.insert(to, extents.removeAt(from)));
            },
          ),
        ),
      ),
    );
    expect(tester.getTopLeft(find.byKey(const ValueKey(50.0))).dy, 100);

    final gesture = await tester.startGesture(const Offset(10, 5));
    await gesture.moveTo(const Offset(10, 9));
    await gesture.moveTo(const Offset(10, 165));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 125));
    await gesture.up();
    expect(drops, isEmpty);
    await tester.pumpAndSettle();

    expect(drops, [(0, 4)]);
    expect(extents, [20, 30, 40, 50, 10]);
    expect(tester.getTopLeft(find.byKey(const ValueKey(10.0))).dy, 140);
    expect(
      calls,
      containsAll([(0, 20.0), (1, 30.0), (2, 40.0), (3, 50.0), (4, 10.0)]),
    );

    tester.view.physicalSize = const Size(200, 180);
    await tester.pump();
    expect(tester.getRect(find.byKey(const ValueKey(50.0))), const Rect.fromLTWH(0, 120, 200, 60));
  });
}
