import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final position = FixedScrollMetrics(
    minScrollExtent: 0,
    maxScrollExtent: 100,
    pixels: 95,
    viewportDimension: 100,
    axisDirection: AxisDirection.down,
    devicePixelRatio: 1,
  );

  test(
    'an explicit clamping ancestor takes precedence over ambient bounce',
    () {
      const ambient = BouncingScrollPhysics();
      const accepting = AlwaysScrollableScrollPhysics();
      const rejecting = NeverScrollableScrollPhysics();
      const clamp = ClampingScrollPhysics();

      expect(
        accepting.applyTo(ambient).applyBoundaryConditions(position, 110),
        0,
      );
      expect(
        rejecting
            .applyTo(accepting)
            .applyTo(ambient)
            .applyBoundaryConditions(position, 110),
        0,
      );
      for (final policy in <ScrollPhysics>[
        accepting.applyTo(clamp).applyTo(ambient),
        rejecting.applyTo(clamp).applyTo(ambient),
        rejecting.applyTo(accepting.applyTo(clamp)).applyTo(ambient),
        clamp.applyTo(ambient),
      ]) {
        expect(policy.applyBoundaryConditions(position, 110), 10);
      }
    },
  );
}
