import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

FixedScrollMetrics position(double pixels) => FixedScrollMetrics(
  minScrollExtent: 0,
  maxScrollExtent: 100,
  pixels: pixels,
  viewportDimension: 100,
  axisDirection: AxisDirection.down,
  devicePixelRatio: 1,
);

void main() {
  test(
    'clamping owns bounds and release but inherits bounce drag and fling input',
    () {
      for (final rate in ScrollDecelerationRate.values) {
        final bounce = BouncingScrollPhysics(decelerationRate: rate);
        final policy = const ClampingScrollPhysics().applyTo(bounce);
        final fast = rate == ScrollDecelerationRate.fast;
        expect(policy.applyBoundaryConditions(position(95), 110), 10);
        expect(policy.applyBoundaryConditions(position(120), 110), 0);
        expect(policy.applyBoundaryConditions(position(120), 125), 5);
        expect(policy.applyPhysicsToUserOffset(position(95), -10), -10);
        expect(
          policy.applyPhysicsToUserOffset(position(120), 10),
          closeTo(fast ? 10 : 4.212, 1e-9),
        );
        expect(
          policy.applyPhysicsToUserOffset(position(120), -10),
          closeTo(fast ? -1.664 : -3.328, 1e-9),
        );
        expect(policy.minFlingVelocity, 100);
        expect(policy.maxFlingVelocity, fast ? 64000 : 8000);
        expect(policy.dragStartDistanceMotionThreshold, 3.5);
        expect(policy.carriedMomentum(1500), bounce.carriedMomentum(1500));
        expect(policy.spring.mass, fast ? 0.3 : 0.5);
        expect(
          policy.createBallisticSimulation(position(50), 1000),
          isA<ClampingScrollSimulation>(),
        );
      }
    },
  );

  test(
    'reversing the order keeps bounce bounds and uses the outer deceleration',
    () {
      final policy = const BouncingScrollPhysics(
        decelerationRate: ScrollDecelerationRate.fast,
      ).applyTo(const ClampingScrollPhysics());
      expect(policy.applyBoundaryConditions(position(95), 110), 0);
      expect(policy.applyPhysicsToUserOffset(position(120), 10), 10);
      expect(
        policy.applyPhysicsToUserOffset(position(120), -10),
        closeTo(-1.664, 1e-9),
      );
      expect(policy.minFlingVelocity, 100);
      expect(policy.maxFlingVelocity, 64000);
      expect(
        policy.createBallisticSimulation(position(50), 1000),
        isA<BouncingScrollSimulation>(),
      );
    },
  );

  testWidgets(
    'layered clamping stops a real drag without going past the extent',
    (WidgetTester tester) async {
      final controller = ScrollController(initialScrollOffset: 95);
      addTearDown(controller.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: SizedBox.square(
              dimension: 100,
              child: ListView(
                controller: controller,
                physics: const ClampingScrollPhysics().applyTo(
                  const BouncingScrollPhysics(),
                ),
                children: const [SizedBox(height: 100), SizedBox(height: 100)],
              ),
            ),
          ),
        ),
      );
      expect(controller.offset, 95);
      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(ListView)),
      );
      for (var i = 0; i < 3; i++) {
        await gesture.moveBy(const Offset(0, -30));
        await tester.pump(const Duration(milliseconds: 80));
      }
      expect(controller.offset, 100);
      await gesture.up();
      await tester.pumpAndSettle();
      expect(controller.offset, 100);
    },
  );
}
