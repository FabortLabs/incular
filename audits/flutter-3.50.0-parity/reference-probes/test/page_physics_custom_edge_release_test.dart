import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _EdgeRelease extends Simulation {
  _EdgeRelease(this.from, this.delta);

  final double from;
  final double delta;

  @override
  double x(double time) => from + delta * time.clamp(0, 1);
  @override
  double dx(double time) => time < 1 ? delta : 0;
  @override
  bool isDone(double time) => time >= 1;
}

class _CustomEdge extends ScrollPhysics {
  const _CustomEdge({super.parent, this.stop = false});
  final bool stop;

  @override
  _CustomEdge applyTo(ScrollPhysics? ancestor) =>
      _CustomEdge(parent: buildParent(ancestor), stop: stop);

  @override
  Simulation? createBallisticSimulation(
    ScrollMetrics position,
    double velocity,
  ) => stop
      ? null
      : _EdgeRelease(position.pixels, position.pixels <= 0 ? 20 : -20);
}

FixedScrollMetrics _metrics(double pixels) => FixedScrollMetrics(
  minScrollExtent: 0,
  maxScrollExtent: 400,
  pixels: pixels,
  viewportDimension: 100,
  axisDirection: AxisDirection.down,
  devicePixelRatio: 1,
);

void main() {
  test(
    'page release gives only outward motion at the edges to the custom parent',
    () {
      const page = PageScrollPhysics(parent: _CustomEdge());
      for (final policy in [
        page,
        const AlwaysScrollableScrollPhysics().applyTo(page),
        const NeverScrollableScrollPhysics().applyTo(page),
      ]) {
        final inside = policy.createBallisticSimulation(_metrics(35), 300)!;
        expect(inside, isA<ScrollSpringSimulation>());
        expect(inside.x(10), 100);
        for (final (pixels, velocity, quarter) in [
          (0.0, -300.0, 5.0),
          (-35.0, 0.0, -30.0),
          (400.0, 300.0, 395.0),
          (435.0, 0.0, 430.0),
        ]) {
          final release = policy.createBallisticSimulation(
            _metrics(pixels),
            velocity,
          )!;
          expect(release, isA<_EdgeRelease>());
          expect(release.x(.25), quarter);
        }
        for (final (pixels, velocity, target) in [
          (-35.0, 300.0, 0.0),
          (435.0, -300.0, 400.0),
        ]) {
          final release = policy.createBallisticSimulation(
            _metrics(pixels),
            velocity,
          )!;
          expect(release, isA<ScrollSpringSimulation>());
          expect(release.x(10), target);
        }
      }
      const stopping = PageScrollPhysics(parent: _CustomEdge(stop: true));
      expect(stopping.createBallisticSimulation(_metrics(-35), 0), isNull);
    },
  );
}
