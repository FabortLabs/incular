import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _TwoBaselines extends LeafRenderObjectWidget {
  const _TwoBaselines({this.alpha = 50, this.ideo = 60});

  final double? alpha;
  final double? ideo;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _BaselineBox(alpha, ideo);

  @override
  void updateRenderObject(BuildContext context, _BaselineBox renderObject) {
    if (renderObject.alpha != alpha || renderObject.ideo != ideo) {
      renderObject
        ..alpha = alpha
        ..ideo = ideo
        ..markNeedsLayout();
    }
  }
}

class _BaselineBox extends RenderBox {
  _BaselineBox(this.alpha, this.ideo);

  double? alpha;
  double? ideo;

  @override
  Size computeDryLayout(BoxConstraints constraints) =>
      constraints.constrain(const Size.square(100));

  @override
  void performLayout() {
    size = computeDryLayout(constraints);
  }

  @override
  double? computeDryBaseline(
    BoxConstraints constraints,
    TextBaseline baseline,
  ) => switch (baseline) {
    TextBaseline.alphabetic => alpha,
    TextBaseline.ideographic => ideo,
  };

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      computeDryBaseline(constraints, baseline);
}

class _ActualBaselineProbe extends SingleChildRenderObjectWidget {
  const _ActualBaselineProbe({required super.child});

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _ActualBaselineProbeBox();
}

class _ActualBaselineProbeBox extends RenderProxyBox {
  (double?, double?)? measured;

  @override
  void performLayout() {
    super.performLayout();
    measured = (
      child!.getDistanceToBaseline(TextBaseline.alphabetic, onlyReal: true),
      child!.getDistanceToBaseline(TextBaseline.ideographic, onlyReal: true),
    );
  }
}

void main() {
  testWidgets('Align and Padding shift each real baseline independently', (
    tester,
  ) async {
    const bounds = BoxConstraints(maxWidth: 300, maxHeight: 300);
    for (final (alpha, ideo, expected) in [
      (50.0, 60.0, (92.5, 102.5)),
      (null, 60.0, (null, 102.5)),
      (50.0, null, (92.5, null)),
    ]) {
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: _ActualBaselineProbe(
              child: Align(
                heightFactor: 1.5,
                child: Padding(
                  padding: const EdgeInsets.only(top: 10, bottom: 20),
                  child: _TwoBaselines(alpha: alpha, ideo: ideo),
                ),
              ),
            ),
          ),
        ),
      );
      final box = tester.renderObject<_ActualBaselineProbeBox>(
        find.byType(_ActualBaselineProbe),
      );
      expect(box.measured, expected);
      expect((
        box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
        box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
      ), expected);
      expect(
        tester.getTopLeft(find.byType(_TwoBaselines)).dy -
            tester.getTopLeft(find.byType(_ActualBaselineProbe)).dy,
        42.5,
      );
    }
  });

  testWidgets(
    'flex dry baseline uses the requested policy unless layout is baseline-aligned',
    (tester) async {
      const bounds = BoxConstraints(maxWidth: 300, maxHeight: 300);
      for (final (alignment, configured, alpha, ideo) in [
        (CrossAxisAlignment.center, TextBaseline.alphabetic, 50.0, 60.0),
        (CrossAxisAlignment.baseline, TextBaseline.ideographic, 60.0, 60.0),
      ]) {
        for (final (requested, dy) in [
          (TextBaseline.ideographic, 10.0),
          (TextBaseline.alphabetic, 20.0),
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: Baseline(
                  baseline: 70,
                  baselineType: requested,
                  child: Row(
                    crossAxisAlignment: alignment,
                    textBaseline: configured,
                    children: const [_TwoBaselines()],
                  ),
                ),
              ),
            ),
          );
          final flex = tester.renderObject<RenderFlex>(find.byType(Row));
          expect(flex.getDryBaseline(bounds, TextBaseline.ideographic), ideo);
          expect(flex.getDryBaseline(bounds, TextBaseline.alphabetic), alpha);
          expect(
            tester.getTopLeft(find.byType(Row)).dy -
                tester.getTopLeft(find.byType(Baseline)).dy,
            dy,
          );
        }
      }
    },
  );

  testWidgets(
    'overflow boxes shift both real baseline policies independently',
    (tester) async {
      const bounds = BoxConstraints(
        maxWidth: 120,
        minHeight: 70,
        maxHeight: 100,
      );
      for (final (dy, wrap) in <(double, Widget Function(Widget))>[
        (30, (child) => OverflowBox(minHeight: 0, maxHeight: 40, child: child)),
        (
          -15,
          (child) => SizedOverflowBox(size: const Size(50, 40), child: child),
        ),
        (10, (child) => FractionallySizedBox(heightFactor: 0.5, child: child)),
      ]) {
        for (final (alpha, ideo) in <(double?, double?)>[
          (50, 60),
          (null, 60),
          (50, null),
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: ConstrainedBox(
                  constraints: bounds,
                  child: _ActualBaselineProbe(
                    child: wrap(_TwoBaselines(alpha: alpha, ideo: ideo)),
                  ),
                ),
              ),
            ),
          );
          final box = tester.renderObject<_ActualBaselineProbeBox>(
            find.byType(_ActualBaselineProbe),
          );
          final expected = (
            alpha == null ? null : alpha + dy,
            ideo == null ? null : ideo + dy,
          );
          expect(box.measured, expected);
          expect((
            box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
            box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
          ), expected);
          expect(
            tester.getTopLeft(find.byType(_TwoBaselines)).dy -
                tester.getTopLeft(find.byType(_ActualBaselineProbe)).dy,
            dy,
          );
        }
      }
    },
  );

  testWidgets(
    'constraint and fit wrappers keep real baselines in layout space',
    (tester) async {
      const finite = BoxConstraints(maxWidth: 80, maxHeight: 70);
      for (final (bounds, size, dy, wrap)
          in <(BoxConstraints, Size, double, Widget Function(Widget))>[
            (
              finite,
              const Size(60, 30),
              0,
              (child) => ConstrainedBox(
                constraints: const BoxConstraints.tightFor(
                  width: 60,
                  height: 30,
                ),
                child: child,
              ),
            ),
            (
              const BoxConstraints(maxWidth: 80),
              const Size(80, 40),
              0,
              (child) => LimitedBox(maxHeight: 40, child: child),
            ),
            (
              finite,
              const Size(100, 100),
              0,
              (child) => FittedBox(child: child),
            ),
            (
              finite,
              const Size(80, 40),
              0,
              (child) => AspectRatio(aspectRatio: 2, child: child),
            ),
            (
              finite,
              const Size(100, 100),
              -15,
              (child) =>
                  UnconstrainedBox(clipBehavior: Clip.hardEdge, child: child),
            ),
          ]) {
        for (final (alpha, ideo) in <(double?, double?)>[
          (50, 60),
          (null, 60),
          (50, null),
        ]) {
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Column(
                children: [
                  ConstrainedBox(
                    constraints: bounds,
                    child: _ActualBaselineProbe(
                      child: wrap(_TwoBaselines(alpha: alpha, ideo: ideo)),
                    ),
                  ),
                ],
              ),
            ),
          );
          final box = tester.renderObject<_ActualBaselineProbeBox>(
            find.byType(_ActualBaselineProbe),
          );
          final expected = (
            alpha == null ? null : alpha + dy,
            ideo == null ? null : ideo + dy,
          );
          expect(box.measured, expected);
          expect((
            box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
            box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
          ), expected);
          expect(tester.getSize(find.byType(_TwoBaselines)), size);
          if (dy != 0) {
            expect(
              tester.getTopLeft(find.byType(_TwoBaselines)).dy -
                  tester.getTopLeft(find.byType(_ActualBaselineProbe)).dy,
              dy,
            );
          }
        }
      }
    },
  );

  testWidgets('size notification and ticker mode preserve child baselines', (
    tester,
  ) async {
    const bounds = BoxConstraints(maxWidth: 120, maxHeight: 100);
    var notifications = 0;
    for (final (height, alpha, ideo, reports)
        in <(double, double?, double?, int)>[
          (30, 50, 60, 0),
          (30, null, 60, 0),
          (45, 50, null, 1),
          (45, 50, 60, 1),
        ]) {
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: _ActualBaselineProbe(
              child: NotificationListener<SizeChangedLayoutNotification>(
                onNotification: (_) {
                  notifications++;
                  return true;
                },
                child: SizeChangedLayoutNotifier(
                  child: TickerMode(
                    enabled: false,
                    child: SizedBox(
                      width: 80,
                      height: height,
                      child: _TwoBaselines(alpha: alpha, ideo: ideo),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final box = tester.renderObject<_ActualBaselineProbeBox>(
        find.byType(_ActualBaselineProbe),
      );
      expect(box.measured, (alpha, ideo));
      expect(
        (
          box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
          box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
        ),
        (alpha, ideo),
      );
      expect(notifications, reports);
    }
  });

  testWidgets('stacks and wraps select each real baseline independently', (
    tester,
  ) async {
    const first = _TwoBaselines(alpha: 50, ideo: 20);
    const second = _TwoBaselines(alpha: 10, ideo: 60);
    const bounds = BoxConstraints(maxWidth: 70, maxHeight: 150);
    for (final (child, expected) in <(Widget, (double?, double?))>[
      (
        const Stack(
          children: [
            first,
            Positioned(top: 12, child: second),
          ],
        ),
        (22.0, 20.0),
      ),
      (const IndexedStack(index: 1, children: [first, second]), (10.0, 60.0)),
      (
        const IndexedStack(index: null, children: [first, second]),
        (null, null),
      ),
      (
        const Wrap(
          runSpacing: 4,
          children: [
            SizedBox(width: 40, height: 30, child: first),
            SizedBox(width: 40, height: 30, child: second),
          ],
        ),
        (44.0, 20.0),
      ),
    ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: _ActualBaselineProbe(child: child),
            ),
          ),
        ),
      );
      final box = tester.renderObject<_ActualBaselineProbeBox>(
        find.byType(_ActualBaselineProbe),
      );
      expect(box.measured, expected);
      expect((
        box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
        box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
      ), expected);
    }
  });

  testWidgets('table row placement uses the configured text baseline', (
    tester,
  ) async {
    const cellA = ValueKey('A');
    const cellB = ValueKey('B');
    RenderTable? original;
    for (final (policy, ai, bi, row, ay, by)
        in <(TextBaseline, double?, double?, double?, double, double)>[
          (TextBaseline.ideographic, 30, 5, 30, 0, 25),
          (TextBaseline.alphabetic, 30, 5, 35, 25, 0),
          (TextBaseline.ideographic, 30, null, 30, 0, 30),
          (TextBaseline.ideographic, null, null, null, 0, 0),
        ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: _ActualBaselineProbe(
              child: Table(
                defaultColumnWidth: const FixedColumnWidth(30),
                defaultVerticalAlignment: TableCellVerticalAlignment.baseline,
                textBaseline: policy,
                children: [
                  TableRow(
                    children: [
                      TableCell(
                        verticalAlignment: TableCellVerticalAlignment.baseline,
                        child: SizedBox(
                          key: cellA,
                          height: 40,
                          child: _TwoBaselines(alpha: 10, ideo: ai),
                        ),
                      ),
                      SizedBox(
                        key: cellB,
                        height: 40,
                        child: _TwoBaselines(alpha: 35, ideo: bi),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      final table = tester.renderObject<RenderTable>(find.byType(Table));
      original ??= table;
      expect(table, same(original));
      final box = tester.renderObject<_ActualBaselineProbeBox>(
        find.byType(_ActualBaselineProbe),
      );
      expect(box.measured, (row, row));
      final top = tester.getTopLeft(find.byType(Table)).dy;
      expect(tester.getTopLeft(find.byKey(cellA)).dy - top, ay);
      expect(tester.getTopLeft(find.byKey(cellB)).dy - top, by);
    }
  });

  testWidgets('ListBody has distinct dry and real baseline order', (
    tester,
  ) async {
    const first = _TwoBaselines(alpha: 50, ideo: null);
    const second = _TwoBaselines(alpha: 10, ideo: 60);
    for (final (axis, reverse, actual, dry)
        in <(Axis, bool, (double?, double?), (double?, double?))>[
          (Axis.vertical, false, (50, 160), (50, 160)),
          (Axis.vertical, true, (150, 60), (10, 60)),
          (Axis.horizontal, false, (50, 60), (10, 60)),
          (Axis.horizontal, true, (50, 60), (10, 60)),
        ]) {
      final bounds = axis == Axis.vertical
          ? const BoxConstraints(maxWidth: 120)
          : const BoxConstraints(maxHeight: 80);
      final wrapped = ConstrainedBox(
        constraints: bounds,
        child: _ActualBaselineProbe(
          child: ListBody(
            mainAxis: axis,
            reverse: reverse,
            children: const [first, second],
          ),
        ),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: axis == Axis.vertical
              ? Column(children: [wrapped])
              : Row(children: [wrapped]),
        ),
      );
      final box = tester.renderObject<_ActualBaselineProbeBox>(
        find.byType(_ActualBaselineProbe),
      );
      final body = box.child!;
      expect(box.measured, actual);
      // Use a fresh dry tree: Flutter's RenderBox cache shares the same
      // constraint/policy entry for both dry and actual baseline queries.
      final dryBody = RenderListBody(
        axisDirection: switch ((axis, reverse)) {
          (Axis.vertical, false) => AxisDirection.down,
          (Axis.vertical, true) => AxisDirection.up,
          (Axis.horizontal, false) => AxisDirection.right,
          (Axis.horizontal, true) => AxisDirection.left,
        },
        children: [_BaselineBox(50, null), _BaselineBox(10, 60)],
      );
      expect((
        dryBody.getDryBaseline(bounds, TextBaseline.alphabetic),
        dryBody.getDryBaseline(bounds, TextBaseline.ideographic),
      ), dry);
      expect(dryBody.getDryLayout(bounds), body.size);
      if (actual.$1 != dry.$1) {
        expect(
          () => body.getDryBaseline(bounds, TextBaseline.alphabetic),
          throwsAssertionError,
        );
      }
    }
  });

  testWidgets('OverflowBar selects each live baseline in both axes', (
    tester,
  ) async {
    for (final (width, direction, actual, dry)
        in <
          (double, VerticalDirection, (double?, double?), (double?, double?))
        >[
          (100, VerticalDirection.down, (10, 20), (10, 20)),
          (60, VerticalDirection.down, (44, 20), (50, 20)),
          (60, VerticalDirection.up, (10, 54), (10, 60)),
        ]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Center(
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: width, maxHeight: 150),
              child: _ActualBaselineProbe(
                child: OverflowBar(
                  overflowSpacing: 4,
                  overflowDirection: direction,
                  children: const [
                    SizedBox(
                      width: 40,
                      height: 30,
                      child: _TwoBaselines(alpha: 50, ideo: 20),
                    ),
                    SizedBox(
                      width: 40,
                      height: 30,
                      child: _TwoBaselines(alpha: 10, ideo: 60),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      final box = tester.renderObject<_ActualBaselineProbeBox>(
        find.byType(_ActualBaselineProbe),
      );
      expect(box.measured, actual);
      // A different height cap gives the dry query its own cache entry.
      // The children are fixed at 30px, so their geometry is unchanged.
      final bounds = BoxConstraints(maxWidth: width, maxHeight: 149);
      expect((
        box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
        box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
      ), dry);
    }
  });

  testWidgets('intrinsic and semantics proxies do not substitute a baseline', (
    tester,
  ) async {
    const bounds = BoxConstraints(maxWidth: 120, maxHeight: 90);
    for (final (wrap, width, reports)
        in <(Widget Function(Widget), double, bool)>[
          ((child) => IntrinsicWidth(stepWidth: 16, child: child), 48, true),
          ((child) => IntrinsicHeight(child: child), 40, true),
          ((child) => Semantics(container: true, child: child), 40, true),
          ((child) => BlockSemantics(child: child), 40, true),
          ((child) => IgnoreBaseline(child: child), 40, false),
        ]) {
      for (final (a, i) in <(double?, double?)>[
        (50, 60),
        (null, 60),
        (50, null),
      ]) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: _ActualBaselineProbe(
                child: wrap(
                  SizedBox(
                    width: 40,
                    height: 30,
                    child: _TwoBaselines(alpha: a, ideo: i),
                  ),
                ),
              ),
            ),
          ),
        );
        final box = tester.renderObject<_ActualBaselineProbeBox>(
          find.byType(_ActualBaselineProbe),
        );
        expect(box.child!.size, Size(width, 30));
        final expected = reports ? (a, i) : (null, null);
        expect(box.measured, expected);
        expect((
          box.child!.getDryBaseline(bounds, TextBaseline.alphabetic),
          box.child!.getDryBaseline(bounds, TextBaseline.ideographic),
        ), expected);
      }
    }
  });
}
