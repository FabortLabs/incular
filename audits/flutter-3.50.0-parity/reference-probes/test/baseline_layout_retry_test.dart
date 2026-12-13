import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class HeightBaseline extends SingleChildRenderObjectWidget {
  const HeightBaseline({required this.reject, super.child});
  final bool reject;

  @override
  RenderHeightBaseline createRenderObject(BuildContext context) =>
      RenderHeightBaseline(reject);

  @override
  void updateRenderObject(BuildContext context, RenderHeightBaseline render) {
    render.reject = reject;
  }
}

class RenderHeightBaseline extends RenderProxyBox {
  RenderHeightBaseline(this._reject);

  bool _reject;
  set reject(bool value) {
    if (_reject == value) return;
    _reject = value;
    markNeedsLayout();
  }

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) {
    if (_reject) throw StateError('authored baseline failure');
    return child!.size.height;
  }
}

void main() {
  testWidgets('a mounted actual baseline can recover without stale placement', (
    tester,
  ) async {
    Widget scene(double target, bool reject) => Align(
      alignment: Alignment.topLeft,
      child: Baseline(
        baseline: target,
        baselineType: TextBaseline.alphabetic,
        child: HeightBaseline(
          reject: reject,
          child: const SizedBox(width: 20, height: 10),
        ),
      ),
    );

    await tester.pumpWidget(scene(20, false));
    final box = find.byType(Baseline);
    final leaf = find.byType(HeightBaseline);
    final render = tester.renderObject(box);
    expect(
      tester.getTopLeft(leaf) - tester.getTopLeft(box),
      const Offset(0, 10),
    );
    await tester.pumpWidget(scene(26, true), phase: EnginePhase.layout);
    expect(tester.takeException(), isA<StateError>());
    await tester.pumpWidget(scene(26, false));
    expect(tester.takeException(), isNull);
    expect(tester.renderObject(box), same(render));
    expect(tester.getSize(leaf), const Size(20, 10));
    expect(
      tester.getTopLeft(leaf) - tester.getTopLeft(box),
      const Offset(0, 16),
    );
  });
}
