import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('inward release from deep bounce targets from the bounded page', (
    WidgetTester tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(100, 100));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    const bounce = BouncingScrollPhysics(
      decelerationRate: ScrollDecelerationRate.fast,
    );
    const physics = PageScrollPhysics(parent: bounce);
    final controller = PageController(viewportFraction: 1.25);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: PageView(
          controller: controller,
          pageSnapping: false,
          physics: bounce,
          children: List<Widget>.filled(6, const SizedBox.expand()),
        ),
      ),
    );
    final position = controller.position;
    expect(position.minScrollExtent, 12.5);
    expect(position.maxScrollExtent, 637.5);
    for (final (edge, outward, inwardVelocity, target) in [
      (12.5, 1.0, 300.0, 137.5),
      (637.5, -1.0, -300.0, 637.5),
    ]) {
      controller.jumpTo(edge);
      await tester.pump();
      final gesture = await tester.startGesture(const Offset(50, 50));
      for (int i = 0; i < 8; i++) {
        await gesture.moveBy(Offset(50 * outward, 0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      expect((position.pixels - edge) * -outward, greaterThan(65));
      final spring = physics.createBallisticSimulation(
        position,
        inwardVelocity,
      )!;
      expect(spring, isA<ScrollSpringSimulation>());
      expect(spring.x(0), closeTo(position.pixels, 1e-9));
      expect(spring.x(10), target);
      expect(
        physics.createBallisticSimulation(position, -inwardVelocity),
        isA<BouncingScrollSimulation>(),
      );
      await gesture.cancel();
      await tester.pumpAndSettle();
    }
    await tester.pumpWidget(const SizedBox());
    controller.dispose();
  });
}
