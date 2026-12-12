import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'restored natural list puts tile ten twenty-five pixels above the viewport',
    (tester) async {
      await tester.pumpWidget(
        RootRestorationScope(
          restorationId: 'root',
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 50,
                height: 100,
                child: CustomScrollView(
                  restorationId: 'list',
                  scrollCacheExtent: const ScrollCacheExtent.pixels(0),
                  slivers: [
                    SliverList.builder(
                      itemCount: 50,
                      itemBuilder: (_, index) =>
                          SizedBox(height: 50, child: Text('Tile $index')),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      ScrollPosition position() =>
          tester.state<ScrollableState>(find.byType(Scrollable)).position;
      void check() {
        expect(position().pixels, 525);
        expect(tester.getTopLeft(find.text('Tile 10')), const Offset(0, -25));
        expect(tester.getTopLeft(find.text('Tile 11')), const Offset(0, 25));
        expect(tester.getTopLeft(find.text('Tile 12')), const Offset(0, 75));
      }

      position().jumpTo(525);
      await tester.pump();
      check();
      await tester.restartAndRestore();
      check();
      final data = await tester.getRestorationData();
      position().jumpTo(0);
      await tester.pump();
      await tester.restoreFrom(data);
      check();
    },
  );
}
