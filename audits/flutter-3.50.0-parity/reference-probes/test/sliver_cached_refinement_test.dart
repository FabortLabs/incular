import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final listView in [false, true]) {
    testWidgets(
      'A cached predecessor reflows an idle list (ListView: $listView)',
      (tester) async {
        final controller = ScrollController();
        final height = ValueNotifier<double>(48);
        addTearDown(controller.dispose);
        addTearDown(height.dispose);
        const anchor = ValueKey('anchor');

        Widget row(BuildContext context, int index) {
          if (index == 18) {
            return ValueListenableBuilder<double>(
              valueListenable: height,
              builder: (context, value, child) => SizedBox(height: value),
            );
          }
          return SizedBox(key: index == 22 ? anchor : null, height: 48);
        }

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 100,
                height: 200,
                child: listView
                    ? ListView.builder(
                        controller: controller,
                        itemCount: 80,
                        itemBuilder: row,
                      )
                    : CustomScrollView(
                        controller: controller,
                        slivers: [
                          SliverList.builder(itemCount: 80, itemBuilder: row),
                        ],
                      ),
              ),
            ),
          ),
        );
        controller.jumpTo(1056);
        await tester.pump();
        expect(controller.offset, 1056);
        expect(tester.getTopLeft(find.byKey(anchor)).dy, 0);
        final mounted = tester.element(find.byKey(anchor));

        for (final newHeight in [80.0, 40.0, 48.0]) {
          height.value = newHeight;
          await tester.pump();
          expect(controller.offset, 1056);
          expect(tester.getTopLeft(find.byKey(anchor)).dy, newHeight - 48);
          expect(tester.element(find.byKey(anchor)), same(mounted));
        }

        controller.jumpTo(1104);
        await tester.pump();
        expect(controller.offset, 1104);
      },
    );
  }
}
