import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a saved page restores to its new pixel position after resize', (
    tester,
  ) async {
    Widget scene(double width) => RootRestorationScope(
      restorationId: 'root',
      child: Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: width,
            height: 100,
            child: PageView(
              restorationId: 'pager',
              children: List<Widget>.generate(
                50,
                (index) => Text('Tile $index'),
              ),
            ),
          ),
        ),
      ),
    );
    ScrollPosition position() =>
        tester.state<ScrollableState>(find.byType(Scrollable)).position;

    await tester.pumpWidget(scene(50));
    position().jumpTo(500);
    await tester.pumpAndSettle();
    expect(find.text('Tile 10'), findsOneWidget);
    final saved = await tester.getRestorationData();

    await tester.pumpWidget(scene(100));
    position().jumpTo(0);
    await tester.pumpAndSettle();
    expect(find.text('Tile 0'), findsOneWidget);

    await tester.restoreFrom(saved);
    expect(position().pixels, 1000);
    expect(find.text('Tile 0'), findsNothing);
    expect(find.text('Tile 10'), findsOneWidget);
  });
}
