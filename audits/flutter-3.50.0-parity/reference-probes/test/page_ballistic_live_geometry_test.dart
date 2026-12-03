import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('page ballistic reads the live position fraction and origin', (
    WidgetTester tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(100, 100));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    const physics = PageScrollPhysics();
    for (final (fraction, offset, target) in <(double, double, double)>[
      (0.75, 35, 75),
      (1.25, 60, 137.5),
    ]) {
      final controller = PageController(viewportFraction: fraction);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: PageView(
            controller: controller,
            pageSnapping: false,
            children: List<Widget>.filled(6, const SizedBox.expand()),
          ),
        ),
      );
      controller.jumpTo(offset);
      await tester.pump();
      final live = controller.position;
      expect(live.pixels, offset);
      expect(live.viewportDimension, 100);
      expect(physics.createBallisticSimulation(live, 300)!.x(10), target);
      // A detached Dart metrics copy has no _PagePosition methods.
      expect(
        physics.createBallisticSimulation(live.copyWith(), 300)!.x(10),
        100,
      );
      await tester.pumpWidget(const SizedBox());
      controller.dispose();
    }
  });
}
