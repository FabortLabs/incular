import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Focus geometry follows the original projected corners', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);

    for (final coefficient in [0.01, 0.02]) {
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: Transform(
              transform: Matrix4.identity()..setEntry(3, 1, coefficient),
              child: Focus(
                focusNode: focus,
                child: const SizedBox.square(dimension: 100),
              ),
            ),
          ),
        ),
      );
      if (!focus.hasFocus) {
        focus.requestFocus();
        await tester.pump();
      }
      final projectedCorner = 100 / (1 + 100 * coefficient);
      expect(focus.offset, Offset.zero);
      expect(focus.rect.width, closeTo(projectedCorner, 0.001));
      expect(focus.rect.height, closeTo(projectedCorner, 0.001));
      expect(focus.size, focus.rect.size);
      expect(focus.hasPrimaryFocus, isTrue);
    }
  });
}
