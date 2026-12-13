import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('AnimatedGrid cache uses physical pixels or viewport multiples', (
    tester,
  ) async {
    final built = <int>{};
    Future<Set<int>> mount(ScrollCacheExtent? extent) async {
      await tester.pumpWidget(const SizedBox.shrink());
      built.clear();
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox(
              width: 200,
              height: 300,
              child: AnimatedGrid(
                initialItemCount: 100,
                scrollCacheExtent: extent,
                gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: 2,
                  mainAxisExtent: 100,
                ),
                itemBuilder: (context, index, animation) {
                  built.add(index);
                  return const SizedBox.expand();
                },
              ),
            ),
          ),
        ),
      );
      return Set<int>.of(built);
    }

    expect(await mount(null), List<int>.generate(12, (index) => index).toSet());
    expect(
      await mount(const ScrollCacheExtent.pixels(250)),
      List<int>.generate(12, (index) => index).toSet(),
    );
    expect(
      await mount(const ScrollCacheExtent.viewport(2)),
      List<int>.generate(18, (index) => index).toSet(),
    );
  });
}
