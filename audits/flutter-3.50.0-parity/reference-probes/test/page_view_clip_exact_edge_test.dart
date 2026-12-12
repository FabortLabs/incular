// Authored control for the conservative fixed-extent viewport overflow flag.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('page viewport only clips at the full paint boundary', (tester) async {
    for (final (count, fraction, padEnds, overflow) in <(int, double, bool, bool)>[
      (0, 1, true, false),
      (1, 0.5, false, false),
      (1, 1, true, true),
    ]) {
      final controller = PageController(viewportFraction: fraction);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: PageView.builder(
            controller: controller,
            padEnds: padEnds,
            itemCount: count,
            itemBuilder: (_, _) => const SizedBox(width: 100, height: 100),
          ),
        ),
      );
      final viewport = tester.renderObject<RenderViewport>(find.byType(Viewport));
      expect(viewport.hasVisualOverflow, overflow, reason: '$count page(s), fraction $fraction');
      await tester.pumpWidget(const SizedBox.shrink());
      controller.dispose();
    }
  });
}
