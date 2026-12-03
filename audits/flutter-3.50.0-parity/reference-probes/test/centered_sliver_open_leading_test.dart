import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('lazy sliver before center has its own open leading range', (
    WidgetTester tester,
  ) async {
    const center = ValueKey('center');
    const distant = ValueKey(7);
    final scroll = ScrollController();
    addTearDown(scroll.dispose);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 200,
            height: 100,
            child: CustomScrollView(
              controller: scroll,
              center: center,
              cacheExtent: 20,
              slivers: [
                SliverFixedExtentList.builder(
                  itemExtent: 40,
                  itemBuilder: (context, index) =>
                      index < 8 ? SizedBox(key: ValueKey(index)) : null,
                ),
                const SliverToBoxAdapter(
                  key: center,
                  child: SizedBox(height: 160),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    expect(scroll.position.minScrollExtent, double.negativeInfinity);
    expect(scroll.position.maxScrollExtent, 60);
    expect(scroll.offset, 0);

    scroll.jumpTo(-315);
    await tester.pump();
    expect(scroll.position.minScrollExtent, -320);
    expect(scroll.position.maxScrollExtent, 60);
    expect(scroll.offset, -315);
    expect(
      tester.getRect(find.byKey(distant)),
      const Rect.fromLTWH(0, -5, 200, 40),
    );
  });
}
