import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'the five stock applyTo orders retain boundary and release ownership',
    () {
      const bounce = BouncingScrollPhysics();
      const clamp = ClampingScrollPhysics();
      const never = NeverScrollableScrollPhysics();
      const always = AlwaysScrollableScrollPhysics();
      const page = PageScrollPhysics();
      final inner = FixedScrollMetrics(
        minScrollExtent: 0,
        maxScrollExtent: 200,
        pixels: 40,
        viewportDimension: 100,
        axisDirection: AxisDirection.down,
        devicePixelRatio: 1,
      );
      final edge = inner.copyWith(pixels: 195);
      for (final (physics, accepts, rejection, snaps, implicit) in [
        (
          bounce.applyTo(clamp.applyTo(never.applyTo(always.applyTo(page)))),
          false,
          0.0,
          false,
          true,
        ),
        (
          clamp.applyTo(never.applyTo(always.applyTo(page.applyTo(bounce)))),
          false,
          5.0,
          false,
          true,
        ),
        (
          never.applyTo(always.applyTo(page.applyTo(bounce.applyTo(clamp)))),
          false,
          0.0,
          true,
          false,
        ),
        (
          always.applyTo(page.applyTo(bounce.applyTo(clamp.applyTo(never)))),
          true,
          0.0,
          true,
          true,
        ),
        (
          page.applyTo(bounce.applyTo(clamp.applyTo(never.applyTo(always)))),
          false,
          0.0,
          true,
          false,
        ),
      ]) {
        expect(
          physics.shouldAcceptUserOffset(inner),
          accepts,
          reason: '$physics',
        );
        expect(
          physics.applyBoundaryConditions(edge, 205),
          rejection,
          reason: '$physics',
        );
        expect(physics.allowImplicitScrolling, implicit, reason: '$physics');
        expect(
          physics.allowSelectionEdgeScrolling,
          isFalse,
          reason: '$physics',
        );
        final settle = physics.createBallisticSimulation(inner, 0);
        if (snaps) {
          expect(settle, isNotNull, reason: '$physics');
          expect(settle!.x(0), 40, reason: '$physics');
          expect(settle.x(3), closeTo(0, 1e-6), reason: '$physics');
        } else {
          expect(settle, isNull, reason: '$physics');
        }
      }

      const fast = BouncingScrollPhysics(
        decelerationRate: ScrollDecelerationRate.fast,
      );
      expect(fast.applyTo(always).frictionFactor(0), .26);
      expect(fast.applyTo(always).spring.mass, .3);
    },
  );
}
