import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('parallel lazy lane resolves before the following sliver', (
    WidgetTester tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final indices = <int>[];
    final footer = GlobalKey();
    final last = GlobalKey();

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
              cacheExtent: 0,
              slivers: [
                SliverCrossAxisGroup(
                  slivers: [
                    const SliverToBoxAdapter(child: SizedBox(height: 160)),
                    SliverGrid(
                      gridDelegate:
                          const SliverGridDelegateWithFixedCrossAxisCount(
                            crossAxisCount: 1,
                            mainAxisExtent: 40,
                          ),
                      delegate: SliverChildBuilderDelegate((context, index) {
                        indices.add(index);
                        if (index >= 8) {
                          return null;
                        }
                        return SizedBox(key: index == 7 ? last : null);
                      }),
                    ),
                  ],
                ),
                SliverToBoxAdapter(
                  child: ColoredBox(
                    key: footer,
                    color: const Color(0xff0000ff),
                    child: const SizedBox(height: 30),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    expect(scroll.position.maxScrollExtent, double.infinity);
    expect(indices, [0, 1, 2]);
    expect(find.byKey(last), findsNothing);
    expect(
      find.byKey(footer).hitTestable(at: Alignment.topCenter),
      findsNothing,
    );

    scroll.jumpTo(225);
    await tester.pump();
    expect(scroll.offset, 225);
    expect(scroll.position.maxScrollExtent, 250);
    expect(
      tester.getRect(find.byKey(last)),
      const Rect.fromLTWH(100, 55, 100, 40),
    );
    expect(
      tester.getRect(find.byKey(footer)),
      const Rect.fromLTWH(0, 95, 200, 30),
    );
    expect(indices, contains(8));
    expect(
      find.byKey(footer).hitTestable(at: Alignment.topCenter),
      findsOneWidget,
    );

    scroll.jumpTo(250);
    await tester.pump();
    expect(
      tester.getRect(find.byKey(footer)),
      const Rect.fromLTWH(0, 70, 200, 30),
    );
  });
}
