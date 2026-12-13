import 'dart:ui' as ui show ImageFilter;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _MeasureBaseline extends SingleChildRenderObjectWidget {
  const _MeasureBaseline({super.key, required super.child});

  @override
  _RenderMeasureBaseline createRenderObject(BuildContext context) =>
      _RenderMeasureBaseline();
}

class _RenderMeasureBaseline extends RenderProxyBox {
  double? actual;
  double? actualIdeographic;

  @override
  void performLayout() {
    super.performLayout();
    actual = child?.getDistanceToBaseline(
      TextBaseline.alphabetic,
      onlyReal: true,
    );
    actualIdeographic = child?.getDistanceToBaseline(
      TextBaseline.ideographic,
      onlyReal: true,
    );
  }
}

class _PolicyMetrics extends LeafRenderObjectWidget {
  const _PolicyMetrics(this.ideographic);
  final double? ideographic;

  @override
  _PolicyBox createRenderObject(BuildContext context) =>
      _PolicyBox(ideographic);

  @override
  void updateRenderObject(BuildContext context, _PolicyBox renderObject) {
    if (renderObject.ideographic != ideographic) {
      renderObject.ideographic = ideographic;
      renderObject.markNeedsLayout();
    }
  }
}

class _PolicyBox extends RenderBox {
  _PolicyBox(this.ideographic);
  double? ideographic;

  double? _baseline(TextBaseline policy) =>
      policy == TextBaseline.alphabetic ? 10 : ideographic;

  @override
  Size computeDryLayout(BoxConstraints constraints) =>
      constraints.constrain(const Size(16, 40));

  @override
  void performLayout() {
    size = computeDryLayout(constraints);
  }

  @override
  double? computeDryBaseline(BoxConstraints constraints, TextBaseline policy) =>
      _baseline(policy);

  @override
  double? computeDistanceToActualBaseline(TextBaseline policy) =>
      _baseline(policy);
}

void main() {
  testWidgets(
    'semantics and backdrop proxies forward and clear real baselines',
    (tester) async {
      const bounds = BoxConstraints.tightFor(width: 40, height: 20);
      const outer = ValueKey('outer');
      const leaf = ValueKey('leaf');
      const proxy = ValueKey('proxy');
      for (final isBackdrop in [false, true]) {
        RenderBox? retained;
        for (final hasBaseline in [false, true, null, false]) {
          final Widget? child = hasBaseline == null
              ? null
              : _MeasureBaseline(
                  key: leaf,
                  child: hasBaseline
                      ? const Text('Ag', textDirection: TextDirection.ltr)
                      : const SizedBox(width: 40, height: 20),
                );
          await tester.pumpWidget(
            Center(
              child: SizedBox(
                width: 40,
                height: 20,
                child: _MeasureBaseline(
                  key: outer,
                  child: isBackdrop
                      ? BackdropFilter(
                          key: proxy,
                          filter: ui.ImageFilter.blur(sigmaX: 1, sigmaY: 1),
                          child: child,
                        )
                      : Semantics(key: proxy, child: child),
                ),
              ),
            ),
          );
          final render = tester.renderObject<RenderBox>(find.byKey(proxy));
          retained ??= render;
          expect(render, same(retained));
          expect(render.getDryLayout(bounds), const Size(40, 20));

          final measured = tester
              .renderObject<_RenderMeasureBaseline>(find.byKey(outer))
              .actual;
          final measuredLeaf = hasBaseline == null
              ? null
              : tester.renderObject<_RenderMeasureBaseline>(find.byKey(leaf));
          final dry = measuredLeaf?.getDryBaseline(
            bounds,
            TextBaseline.alphabetic,
          );
          expect(measured != null, hasBaseline == true);
          expect(measured, measuredLeaf?.actual);
          expect(dry != null, hasBaseline == true);
          expect(render.getDryBaseline(bounds, TextBaseline.alphabetic), dry);
        }
      }
    },
  );
  testWidgets(
    'ordinary clips forward their retained child baseline in every clip mode',
    (tester) async {
      const bounds = BoxConstraints(maxWidth: 60, maxHeight: 50);
      const proxyKey = ValueKey('clip');
      const leaf = Text(
        'a',
        textDirection: TextDirection.ltr,
        style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
      );
      for (final kind in [0, 1, 2, 3]) {
        RenderBox? retained;
        for (final mode in Clip.values) {
          final Widget clip = switch (kind) {
            0 => ClipRect(key: proxyKey, clipBehavior: mode, child: leaf),
            1 => ClipRRect(
              key: proxyKey,
              clipBehavior: mode,
              borderRadius: BorderRadius.circular(3),
              child: leaf,
            ),
            2 => ClipOval(key: proxyKey, clipBehavior: mode, child: leaf),
            _ => ClipPath(key: proxyKey, clipBehavior: mode, child: leaf),
          };
          await tester.pumpWidget(
            Center(
              child: ConstrainedBox(
                constraints: bounds,
                child: _MeasureBaseline(child: clip),
              ),
            ),
          );
          final box = tester.renderObject<RenderBox>(find.byKey(proxyKey));
          retained ??= box;
          expect(box, same(retained));
          expect(box.getDryLayout(bounds), const Size(16, 16));
          expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), 12);
          expect(box.size, const Size(16, 16));
          expect(
            tester
                .renderObject<_RenderMeasureBaseline>(
                  find.byType(_MeasureBaseline),
                )
                .actual,
            12,
          );
        }
      }
    },
  );
  testWidgets(
    'childless pointer proxies take the full bounded size in dry layout',
    (tester) async {
      const bounds = BoxConstraints(
        minWidth: 4,
        maxWidth: 100,
        minHeight: 7,
        maxHeight: 80,
      );
      const proxyKey = ValueKey('input');
      for (final proxy in [
        const Listener(key: proxyKey),
        const MouseRegion(key: proxyKey),
      ]) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(constraints: bounds, child: proxy),
          ),
        );
        final box = tester.renderObject<RenderBox>(find.byKey(proxyKey));
        expect(box.getDryLayout(bounds), const Size(100, 80));
        expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), null);
        expect(box.size, const Size(100, 80));
      }
    },
  );

  testWidgets('pointer and repaint proxies do not drop text baselines', (
    tester,
  ) async {
    const bounds = BoxConstraints(maxWidth: 60, maxHeight: 50);
    const proxyKey = ValueKey('input');
    const leaf = Text(
      'a',
      textDirection: TextDirection.ltr,
      style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
    );
    for (final proxy in [
      const Listener(key: proxyKey, child: leaf),
      const MouseRegion(key: proxyKey, child: leaf),
      const IgnorePointer(key: proxyKey, child: leaf),
      const AbsorbPointer(key: proxyKey, child: leaf),
      const RepaintBoundary(key: proxyKey, child: leaf),
    ]) {
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: _MeasureBaseline(child: proxy),
          ),
        ),
      );
      final box = tester.renderObject<RenderBox>(find.byKey(proxyKey));
      expect(box.getDryLayout(bounds), const Size(16, 16));
      expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), 12);
      expect(
        tester
            .renderObject<_RenderMeasureBaseline>(find.byType(_MeasureBaseline))
            .actual,
        12,
      );
    }
  });

  testWidgets(
    'opacity does not move a baseline-aligned row as its child fades',
    (tester) async {
      const bounds = BoxConstraints(maxWidth: 100, maxHeight: 80);
      const shortKey = ValueKey('short');
      const fadeKey = ValueKey('fade');
      const tall = Text(
        'a',
        textDirection: TextDirection.ltr,
        style: TextStyle(fontFamily: 'FlutterTest', fontSize: 32),
      );
      const short = Text(
        'a',
        key: shortKey,
        textDirection: TextDirection.ltr,
        style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
      );
      RenderBox? retained;
      for (final alpha in [1.0, 0.5, 0.0, 1.0]) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: _MeasureBaseline(
                child: Row(
                  textDirection: TextDirection.ltr,
                  crossAxisAlignment: CrossAxisAlignment.baseline,
                  mainAxisSize: MainAxisSize.min,
                  textBaseline: TextBaseline.alphabetic,
                  children: [
                    Opacity(key: fadeKey, opacity: alpha, child: tall),
                    short,
                  ],
                ),
              ),
            ),
          ),
        );
        final rowFinder = find.byType(Row);
        final row = tester.renderObject<RenderBox>(rowFinder);
        retained ??= row;
        expect(row, same(retained));
        expect(row.size, const Size(48, 32));
        expect(row.getDryBaseline(bounds, TextBaseline.alphabetic), 24);
        expect(
          tester
              .renderObject<_RenderMeasureBaseline>(
                find.byType(_MeasureBaseline),
              )
              .actual,
          24,
        );
        expect(tester.getSize(find.byKey(fadeKey)), const Size(32, 32));
        expect(
          tester.getTopLeft(find.byKey(shortKey)).dy -
              tester.getTopLeft(rowFinder).dy,
          12,
        );
      }
    },
  );
  testWidgets('paint transforms preserve the untransformed text baseline', (
    tester,
  ) async {
    const bounds = BoxConstraints(maxWidth: 60, maxHeight: 50);
    const proxyKey = ValueKey('transform');
    const leaf = Text(
      'a',
      textDirection: TextDirection.ltr,
      style: TextStyle(fontFamily: 'FlutterTest', fontSize: 16),
    );
    for (final proxy in [
      Transform.translate(
        key: proxyKey,
        offset: const Offset(3, 20),
        child: leaf,
      ),
      Transform.scale(key: proxyKey, scale: 1.5, child: leaf),
      Transform.rotate(key: proxyKey, angle: 0.6, child: leaf),
      const ScaleTransition(
        key: proxyKey,
        scale: AlwaysStoppedAnimation(1.5),
        child: leaf,
      ),
      const RotationTransition(
        key: proxyKey,
        turns: AlwaysStoppedAnimation(0.125),
        child: leaf,
      ),
    ]) {
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: _MeasureBaseline(child: proxy),
          ),
        ),
      );
      final box = tester.renderObject<RenderBox>(find.byKey(proxyKey));
      expect(box.size, const Size(16, 16));
      expect(box.getDryLayout(bounds), const Size(16, 16));
      expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), 12);
      expect(
        tester
            .renderObject<_RenderMeasureBaseline>(find.byType(_MeasureBaseline))
            .actual,
        12,
      );
    }
  });
  testWidgets(
    'nested visual proxies preserve distinct or missing baseline policies',
    (tester) async {
      const bounds = BoxConstraints(maxWidth: 80, maxHeight: 100);
      const key = ValueKey('visual chain');
      for (final ideographic in [20.0, null, 22.0]) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: _MeasureBaseline(
                child: Offstage(
                  key: key,
                  offstage: false,
                  child: ClipRect(
                    child: Transform.scale(
                      scale: 2,
                      child: Opacity(
                        opacity: 0,
                        child: RepaintBoundary(
                          child: _PolicyMetrics(ideographic),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final proxy = tester.renderObject<RenderBox>(find.byKey(key));
        final probe = tester.renderObject<_RenderMeasureBaseline>(
          find.byType(_MeasureBaseline),
        );
        expect(proxy.size, const Size(16, 40));
        expect(proxy.getDryBaseline(bounds, TextBaseline.alphabetic), 10);
        expect(
          proxy.getDryBaseline(bounds, TextBaseline.ideographic),
          ideographic,
        );
        expect(probe.actual, 10);
        expect(probe.actualIdeographic, ideographic);
      }
    },
  );

  testWidgets('paint-only proxies forward both baselines', (tester) async {
    const bounds = BoxConstraints(maxWidth: 100, maxHeight: 100);
    const proxyKey = ValueKey('paint');
    const child = _PolicyMetrics(20);
    for (final proxy in [
      const ColoredBox(key: proxyKey, color: Color(0xffffffff), child: child),
      const DecoratedBox(
        key: proxyKey,
        decoration: BoxDecoration(color: Color(0xffffffff)),
        child: child,
      ),
      BackdropFilter(
        key: proxyKey,
        filter: ui.ImageFilter.blur(sigmaX: 1, sigmaY: 1),
        child: child,
      ),
      ImageFiltered(
        key: proxyKey,
        imageFilter: ui.ImageFilter.blur(sigmaX: 2, sigmaY: 2),
        child: child,
      ),
      ImageFiltered(
        key: proxyKey,
        imageFilter: ui.ImageFilter.compose(
          outer: ui.ImageFilter.blur(sigmaX: 2, sigmaY: 2),
          inner: ui.ImageFilter.blur(sigmaX: 1, sigmaY: 1),
        ),
        child: child,
      ),
      const ColorFiltered(
        key: proxyKey,
        colorFilter: ColorFilter.linearToSrgbGamma(),
        child: child,
      ),
    ]) {
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: bounds,
            child: _MeasureBaseline(child: proxy),
          ),
        ),
      );
      final box = tester.renderObject<RenderBox>(find.byKey(proxyKey));
      final probe = tester.renderObject<_RenderMeasureBaseline>(
        find.byType(_MeasureBaseline),
      );
      expect(box.getDryLayout(bounds), const Size(16, 40));
      expect(box.size, const Size(16, 40));
      expect(box.getDryBaseline(bounds, TextBaseline.alphabetic), 10);
      expect(box.getDryBaseline(bounds, TextBaseline.ideographic), 20);
      expect(probe.actual, 10);
      expect(probe.actualIdeographic, 20);
    }
  });
}
