import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('An initially offset mixed list keeps its measured row offsets', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController(initialScrollOffset: 270);
    addTearDown(controller.dispose);
    const sizes = <double>[140, 80, 230, 60, 90];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListView.builder(
          controller: controller,
          itemBuilder: (BuildContext context, int index) => SizedBox(
            key: ValueKey<int>(index),
            height: sizes[index % sizes.length],
          ),
        ),
      ),
    );
    expect(controller.offset, 270);
    const origins = <double>[0, 140, 220, 450, 510, 600, 740, 820];
    for (var index = 0; index < origins.length; index++) {
      final child = find.byKey(ValueKey<int>(index), skipOffstage: false);
      expect(
        tester.getRect(child),
        Rect.fromLTWH(0, origins[index] - 270, 800, sizes[index % 5]),
      );
    }
  });
}
