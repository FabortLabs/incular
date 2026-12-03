import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _TwoBaselines extends LeafRenderObjectWidget {
  const _TwoBaselines();

  @override
  RenderObject createRenderObject(BuildContext context) => _BaselineBox();
}

class _BaselineBox extends RenderBox {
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
    TextBaseline.alphabetic => 50,
    TextBaseline.ideographic => 60,
  };

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      computeDryBaseline(constraints, baseline);
}

void main() {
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
}
