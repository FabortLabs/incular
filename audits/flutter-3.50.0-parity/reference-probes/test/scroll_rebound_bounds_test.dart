import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A resting rebound retargets to the enlarged scroll range', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    Widget scene(int count) => Directionality(
      textDirection: TextDirection.ltr,
      child: ListView(
        controller: controller,
        children: List<Widget>.generate(
          count,
          (index) => SizedBox(height: 100, child: Text('$index')),
        ),
      ),
    );

    await tester.pumpWidget(scene(30));
    final end = controller.position.maxScrollExtent;
    expect(end, 2400);
    controller.jumpTo(end);
    await tester.pump();
    controller.jumpTo(end + 200);
    await tester.pump();
    expect(controller.offset, 2600);
    await tester.pumpWidget(scene(31));
    expect(controller.position.maxScrollExtent, 2500);
    expect(controller.offset, 2600);

    final offsets = <double>[];
    final scrolling = <bool>[];
    do {
      await tester.pump(const Duration(milliseconds: 100));
      offsets.add(controller.offset);
      scrolling.add(controller.position.isScrollingNotifier.value);
      expect(offsets.length, lessThan(13));
    } while (tester.binding.hasScheduledFrame);
    const expected = <double>[
      2560.8745394213283,
      2526.82900195052,
      2511.0758121332533,
      2504.4967813834246,
      2501.8175319041266,
      2500.733723766322,
      2500,
      2500,
    ];
    expect(offsets.length, expected.length);
    for (var i = 0; i < expected.length; i++) {
      expect(offsets[i], closeTo(expected[i], 1e-8));
    }
    expect(scrolling, [true, true, true, true, true, true, false, false]);
  });
}
