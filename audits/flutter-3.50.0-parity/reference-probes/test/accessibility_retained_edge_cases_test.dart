// Authored probe: a semantic leaf and tap label deliberately trim differently.
import 'package:flutter/src/widgets/_accessibility_evaluations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a whitespace label counts as present only for the tap rule', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: Semantics(
            container: true,
            onTap: () {},
            label: ' \uFEFF ',
            child: const SizedBox.square(dimension: 48),
          ),
        ),
      ),
    );
    const tap = LabeledTapTargetEvaluation();
    const leaf = UnlabeledLeafNodeEvaluation();
    expect((await tap.evaluate(tester.binding)).violations, isEmpty);
    expect((await leaf.evaluate(tester.binding)).violations, hasLength(1));

    // Raw nonempty text makes an otherwise passive leaf important, then the
    // leaf rule rejects it after trimming.
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: Semantics(
            container: true,
            label: ' \uFEFF ',
            child: const SizedBox.square(dimension: 48),
          ),
        ),
      ),
    );
    expect((await leaf.evaluate(tester.binding)).violations, hasLength(1));
    semantics.dispose();
  });

  for (final inset in [false, true]) {
    testWidgets('minimum tap size in a scrolled group, inset: $inset', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      const target = ValueKey<String>('target');
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: inset ? Alignment.center : Alignment.topLeft,
            child: SizedBox(
              width: 120,
              height: 100,
              child: SingleChildScrollView(
                controller: scroll,
                child: SizedBox(
                  width: 120,
                  child: Column(
                    children: [
                      const SizedBox(height: 60),
                      Semantics(
                        key: target,
                        container: true,
                        label: 'scroll button',
                        onTap: () {},
                        child: const SizedBox.square(dimension: 40),
                      ),
                      const SizedBox(height: 100),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      const evaluation = MinimumTapTargetEvaluation(size: Size(48, 48));
      scroll.jumpTo(70);
      await tester.pump();
      expect((await evaluation.evaluate(tester.binding)).violations, isEmpty);
      scroll.jumpTo(40);
      await tester.pump();
      final viewport = tester.getRect(find.byType(SingleChildScrollView));
      final visibleTarget = tester.getRect(find.byKey(target));
      expect(visibleTarget.size, const Size(40, 40));
      expect(visibleTarget.left - viewport.left, 40);
      expect(visibleTarget.top - viewport.top, 20);
      expect(tester.getSemantics(find.byKey(target)).label, 'scroll button');

      // Flutter reports no violation for this scroll fixture even after
      // the undersized target is fully inside the viewport. Incular's
      // world-space rectangles distinguish the clipped and visible states.
      expect((await evaluation.evaluate(tester.binding)).violations, isEmpty);
      semantics.dispose();
    });
  }
}
