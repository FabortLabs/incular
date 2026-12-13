import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('oversized pages publish centered finite bounds', (
    WidgetTester tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(100, 100));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    for (final axis in Axis.values) {
      for (final count in [0, 1, 6]) {
        final controller = PageController(viewportFraction: 1.25);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: PageView(
              controller: controller,
              scrollDirection: axis,
              reverse: axis == Axis.vertical,
              padEnds: axis == Axis.horizontal,
              children: List<Widget>.filled(count, const SizedBox.expand()),
            ),
          ),
        );
        expect(controller.position.minScrollExtent, 12.5);
        expect(controller.position.maxScrollExtent, count < 2 ? 12.5 : 637.5);
        expect(controller.offset, 12.5);
        await tester.pumpWidget(const SizedBox());
        controller.dispose();
      }
    }
  });
}
