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

  test('bouncing owns release over page; page defers only at the edge', () {
    final bouncing = const BouncingScrollPhysics().applyTo(
      const PageScrollPhysics(),
    );
    final paging = const PageScrollPhysics().applyTo(
      const BouncingScrollPhysics(),
    );
    final edge = position.copyWith(pixels: 400);
    expect(
      bouncing.createBallisticSimulation(position, 300),
      isA<BouncingScrollSimulation>(),
    );
    final inRange = paging.createBallisticSimulation(position, 300);
    expect(inRange, isA<ScrollSpringSimulation>());
    expect(inRange!.x(10), 100);
    expect(
      paging.createBallisticSimulation(edge, 300),
      isA<BouncingScrollSimulation>(),
    );
    expect(paging.applyBoundaryConditions(edge, 410), 0);
    expect(bouncing.allowImplicitScrolling, isTrue);
    expect(paging.allowImplicitScrolling, isFalse);
    expect(bouncing.allowSelectionEdgeScrolling, isFalse);
    expect(paging.allowSelectionEdgeScrolling, isFalse);
    final layered = const ClampingScrollPhysics().applyTo(bouncing);
    expect(layered.allowSelectionEdgeScrolling, isFalse);
  });

  test('scrollability wrappers delegate page release, not implicit reveal', () {
    for (final receiver in <ScrollPhysics>[
      const AlwaysScrollableScrollPhysics(),
      const NeverScrollableScrollPhysics(),
    ]) {
      final wrapped = receiver.applyTo(const PageScrollPhysics());
      final release = wrapped.createBallisticSimulation(position, 300);
      expect(release, isA<ScrollSpringSimulation>());
      expect(release!.x(10), 100);
      expect(
        wrapped.allowImplicitScrolling,
        receiver is AlwaysScrollableScrollPhysics,
      );
      expect(wrapped.allowSelectionEdgeScrolling, isFalse);
    }
  });
}
