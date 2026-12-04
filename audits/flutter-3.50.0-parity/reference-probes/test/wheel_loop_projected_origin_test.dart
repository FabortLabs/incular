import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Looping wheel row origins follow their painted projection', (
    tester,
  ) async {
    final controller = FixedExtentScrollController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListWheelScrollView.useDelegate(
          controller: controller,
          itemExtent: 100,
          childDelegate: ListWheelChildLoopingListDelegate(
            children: List.generate(
              10,
              (i) => SizedBox(key: ValueKey(i), width: 400, height: 100),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    for (final (double pixels, int index) in [
      (0.0, 0),
      (1000.0, 10),
      (-1000.0, -10),
    ]) {
      controller.jumpTo(pixels);
      await tester.pump();
      expect(controller.selectedItem, index);
      final centered = tester.getTopLeft(find.byKey(const ValueKey(0)));
      final previous = tester.getTopLeft(find.byKey(const ValueKey(9)));
      expect(centered.dx, closeTo(200, .001));
      expect(centered.dy, closeTo(250, .001));
      expect(previous.dx, closeTo(210.137386, .001));
      expect(previous.dy, closeTo(154.3476, .001));
      final row = tester.renderObject<RenderBox>(find.byKey(const ValueKey(9)));
      final Rect bounds = MatrixUtils.transformRect(
        row.getTransformTo(null),
        Offset.zero & row.size,
      );
      expect(bounds.left, closeTo(200.25946, .001));
      expect(bounds.top, closeTo(154.3476, .001));
    }
  });
}
