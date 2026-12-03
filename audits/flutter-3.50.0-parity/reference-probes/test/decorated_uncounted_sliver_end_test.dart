import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An uncounted sliver border leaves the cache limit when the end is found', (
    WidgetTester tester,
  ) async {
    const key = ValueKey<String>('decorated list');
    const black = Color(0xFF000000);
    final controller = ScrollController();
    addTearDown(controller.dispose);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 300,
            height: 100,
            child: CustomScrollView(
              controller: controller,
              slivers: <Widget>[
                DecoratedSliver(
                  key: key,
                  decoration: BoxDecoration(border: Border.all()),
                  sliver: SliverList.builder(
                    itemBuilder: (BuildContext context, int index) {
                      return index < 4 ? const SizedBox(height: 100) : null;
                    },
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    expect(controller.position.maxScrollExtent, double.infinity);
    expect(
      find.byKey(key),
      paints..rect(
        rect: const Rect.fromLTWH(0.5, 0.5, 299, 349),
        color: black,
        style: PaintingStyle.stroke,
        strokeWidth: 1,
      ),
    );
    controller.jumpTo(200);
    await tester.pumpAndSettle();
    expect(controller.position.maxScrollExtent, 300);
    expect(
      find.byKey(key),
      paints..rect(
        rect: const Rect.fromLTWH(0.5, -199.5, 299, 399),
        color: black,
        style: PaintingStyle.stroke,
        strokeWidth: 1,
      ),
    );
  });
}
