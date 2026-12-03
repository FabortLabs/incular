import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _LinearRelease extends Simulation {
  _LinearRelease(this.origin, this.velocity);

  final double origin;
  final double velocity;

  @override
  double x(double time) => origin + velocity * time.clamp(0, 1);
  @override
  double dx(double time) => time < 1 ? velocity : 0;
  @override
  bool isDone(double time) => time >= 1;
}

class _MetricsPolicy extends ScrollPhysics {
  const _MetricsPolicy({super.parent, this.stopRelease = false, this.distance});

  final bool stopRelease;
  final double? distance;

  @override
  _MetricsPolicy applyTo(ScrollPhysics? ancestor) => _MetricsPolicy(
    parent: buildParent(ancestor),
    stopRelease: stopRelease,
    distance: distance,
  );

  @override
  Simulation? createBallisticSimulation(
    ScrollMetrics position,
    double velocity,
  ) => stopRelease || (distance != null && velocity == 0)
      ? null
      : _LinearRelease(position.pixels, distance ?? velocity);

  @override
  bool recommendDeferredLoading(
    double velocity,
    ScrollMetrics metrics,
    BuildContext context,
  ) => metrics.pixels == 100 && velocity == 40;
}

class _DeferLoading extends BouncingScrollPhysics {
  const _DeferLoading({super.parent});

  @override
  _DeferLoading applyTo(ScrollPhysics? ancestor) =>
      _DeferLoading(parent: buildParent(ancestor));

  @override
  bool recommendDeferredLoading(
    double velocity,
    ScrollMetrics metrics,
    BuildContext context,
  ) => true;
}

class _DeferBehavior extends ScrollBehavior {
  const _DeferBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) => const _DeferLoading();
}

class _NeverDeferClamping extends ClampingScrollPhysics {
  const _NeverDeferClamping({super.parent});

  @override
  _NeverDeferClamping applyTo(ScrollPhysics? ancestor) =>
      _NeverDeferClamping(parent: buildParent(ancestor));

  @override
  bool recommendDeferredLoading(
    double velocity,
    ScrollMetrics metrics,
    BuildContext context,
  ) => false;
}

void main() {
  testWidgets('composed physics retains parent hooks with local precedence', (
    tester,
  ) async {
    await tester.pumpWidget(const SizedBox());
    final context = tester.element(find.byType(SizedBox));
    final metrics = FixedScrollMetrics(
      minScrollExtent: 0,
      maxScrollExtent: 800,
      pixels: 100,
      viewportDimension: 600,
      axisDirection: AxisDirection.down,
      devicePixelRatio: 1,
    );
    const parent = _MetricsPolicy();
    for (final wrapper in [
      const AlwaysScrollableScrollPhysics(),
      const NeverScrollableScrollPhysics(),
      const RangeMaintainingScrollPhysics(),
      const AlwaysScrollableScrollPhysics(
        parent: NeverScrollableScrollPhysics(),
      ),
    ]) {
      final policy = wrapper.applyTo(parent);
      final release = policy.createBallisticSimulation(metrics, 40)!;
      expect(release.x(0), 100);
      expect(release.x(.25), 110);
      expect(release.x(1), 140);
      expect(policy.recommendDeferredLoading(40, metrics, context), isTrue);
      expect(policy.recommendDeferredLoading(5000, metrics, context), isFalse);
    }
    final clamping = const ClampingScrollPhysics().applyTo(parent);
    expect(
      clamping.createBallisticSimulation(metrics, 40),
      isA<ClampingScrollSimulation>(),
    );
    expect(clamping.recommendDeferredLoading(40, metrics, context), isTrue);
    final stopping = const _MetricsPolicy(stopRelease: true).applyTo(parent);
    expect(stopping.createBallisticSimulation(metrics, 40), isNull);
  });

  testWidgets('a real drag release uses the composed parent trajectory', (
    tester,
  ) async {
    for (final stop in [false, true]) {
      final position = ScrollController(initialScrollOffset: 100);
      addTearDown(position.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: ListView(
            key: ValueKey(stop),
            controller: position,
            physics: AlwaysScrollableScrollPhysics(
              parent: _MetricsPolicy(stopRelease: stop, distance: 200),
            ),
            children: List<Widget>.filled(10, const SizedBox(height: 140)),
          ),
        ),
      );
      final gesture = await tester.startGesture(const Offset(400, 320));
      for (var i = 0; i < 3; i++) {
        await gesture.moveBy(
          const Offset(0, -30),
          timeStamp: Duration(milliseconds: 16 * (i + 1)),
        );
        await tester.pump(const Duration(milliseconds: 16));
      }
      await gesture.up(timeStamp: const Duration(milliseconds: 64));
      final released = position.offset;
      expect(released, greaterThan(100));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      expect(position.offset, closeTo(released + (stop ? 0 : 50), 0.001));
      await tester.pumpAndSettle();
    }
  });

  testWidgets('explicit clamping inherits the ambient loading decision', (
    tester,
  ) async {
    final position = ScrollController();
    addTearDown(position.dispose);
    final samples = <bool>[];
    Widget scene(ScrollPhysics local) => Directionality(
      textDirection: TextDirection.ltr,
      child: ScrollConfiguration(
        behavior: const _DeferBehavior(),
        child: SingleChildScrollView(
          controller: position,
          physics: local,
          child: Builder(
            builder: (context) {
              samples.add(
                Scrollable.recommendDeferredLoadingForContext(context),
              );
              return const SizedBox(height: 1200);
            },
          ),
        ),
      ),
    );
    await tester.pumpWidget(scene(const ClampingScrollPhysics()));
    expect(samples.last, isTrue);
    expect(
      position.position.physics.applyBoundaryConditions(position.position, -10),
      -10,
    );
    expect(
      position.position.physics.createBallisticSimulation(
        position.position,
        500,
      ),
      isA<ClampingScrollSimulation>(),
    );
    await tester.pumpWidget(scene(const _NeverDeferClamping()));
    expect(samples.last, isFalse);
  });
}
