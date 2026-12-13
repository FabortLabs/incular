import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'removing an actively animating size cancels rather than completes',
    (tester) async {
      var ended = 0;
      Widget box(double side) => Center(
        child: AnimatedSize(
          duration: const Duration(milliseconds: 200),
          onEnd: () => ended++,
          child: SizedBox.square(dimension: side),
        ),
      );

      await tester.pumpWidget(box(100));
      final render = tester.renderObject<RenderAnimatedSize>(
        find.byType(AnimatedSize),
      );
      final controller = render.debugController!;
      final animation = render.debugAnimation!;
      var ticks = 0;
      controller.addListener(() => ticks++);
      await tester.pumpWidget(box(200));
      await tester.pump(const Duration(milliseconds: 100));
      expect(render.size, const Size.square(150));
      expect(controller.value, 0.5);
      expect(ticks, greaterThan(0));
      expect(ended, 0);

      await tester.pumpWidget(const Center());
      final retiredTicks = ticks;
      expect(animation.isDisposed, isTrue);
      expect(controller.isAnimating, isFalse);
      expect(controller.value, 0.5);
      await tester.pump(const Duration(seconds: 1));
      expect(ticks, retiredTicks);
      expect(ended, 0);
    },
  );
}
