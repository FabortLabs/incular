import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final position = FixedScrollMetrics(
    minScrollExtent: 0,
    maxScrollExtent: 400,
    pixels: 35,
    viewportDimension: 100,
    axisDirection: AxisDirection.down,
    devicePixelRatio: 1,
  );

  test(
    'outer clamping overrides a page ballistic but keeps its edge policy',
    () {
      final clamping = const ClampingScrollPhysics().applyTo(
        const PageScrollPhysics(),
      );
      final paging = const PageScrollPhysics().applyTo(
        const ClampingScrollPhysics(),
      );
      final clampRelease = clamping.createBallisticSimulation(position, 300)!;
      final pageRelease = paging.createBallisticSimulation(position, 300)!;
      expect(clampRelease, isA<ClampingScrollSimulation>());
      expect(pageRelease, isA<ScrollSpringSimulation>());
      expect(pageRelease.x(10), 100);
      expect(clamping.allowSelectionEdgeScrolling, isFalse);
      expect(paging.allowSelectionEdgeScrolling, isFalse);
      expect(clamping.allowImplicitScrolling, isTrue);
      expect(paging.allowImplicitScrolling, isFalse);
    },
  );
}
