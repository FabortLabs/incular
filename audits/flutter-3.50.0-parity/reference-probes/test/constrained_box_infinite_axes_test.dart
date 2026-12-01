import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'tight infinite extra axes fill the available size in actual and dry layout',
    (tester) async {
      const cases = [
        (
          BoxConstraints(minWidth: double.infinity, minHeight: 20),
          Size(800, 20),
        ),
        (
          BoxConstraints(minWidth: 20, minHeight: double.infinity),
          Size(20, 600),
        ),
        (BoxConstraints.expand(), Size(800, 600)),
      ];
      for (final (bounds, expected) in cases) {
        await tester.pumpWidget(
          Center(
            child: ConstrainedBox(
              constraints: bounds,
              child: const SizedBox(width: 9, height: 11),
            ),
          ),
        );
        final box = tester.renderObject<RenderConstrainedBox>(
          find.byType(ConstrainedBox),
        );
        expect(box.additionalConstraints, bounds);
        expect(box.size, expected);
        expect(
          box.getDryLayout(const BoxConstraints(maxWidth: 800, maxHeight: 600)),
          expected,
        );
      }
    },
  );
}
