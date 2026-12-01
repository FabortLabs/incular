import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('floating header concealment uses independent timing', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      TestWidgetsApp(
        home: CustomScrollView(
          controller: controller,
          slivers: [
            const SliverFloatingHeader(
              animationStyle: AnimationStyle(
                duration: Duration(seconds: 1),
                reverseDuration: Duration(milliseconds: 200),
                curve: Curves.linear,
                reverseCurve: Curves.easeIn,
              ),
              child: SizedBox(height: 200, child: Text('header')),
            ),
            SliverList.builder(
              itemCount: 100,
              itemBuilder: (_, index) =>
                  SizedBox(height: 100, child: Text('item $index')),
            ),
          ],
        ),
      ),
    );

    final header = find.text('header');
    double top() => tester.getRect(header).top;
    Future<void> drag(double offset) => tester.timedDrag(
      find.byType(CustomScrollView),
      Offset(0, offset),
      const Duration(milliseconds: 500),
    );
    controller.jumpTo(400);
    await tester.pumpAndSettle();
    expect(header, findsNothing);
    await drag(25);
    expect(top(), -175);
    await tester.pump(const Duration(milliseconds: 500));
    expect(top(), -87.5);
    await tester.pump(const Duration(milliseconds: 500));
    expect(top(), 0);

    await drag(-25);
    expect(top(), -25);
    await tester.pump(const Duration(milliseconds: 100));
    expect(top(), closeTo(-25 - 175 * Curves.easeIn.transform(0.5), 0.001));
    await tester.pump(const Duration(milliseconds: 100));
    expect(header, findsNothing);
  });
}
