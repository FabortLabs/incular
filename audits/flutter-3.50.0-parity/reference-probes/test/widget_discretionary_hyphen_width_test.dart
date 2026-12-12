import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Longest-line width includes the taken discretionary marker', (tester) async {
    for (final policy in [Hyphens.hidden, Hyphens.manual]) {
      await tester.pumpWidget(
        Center(
          child: SizedBox(
            width: 49,
            child: Center(
              child: Text(
                'abc\u00adde',
                style: const TextStyle(fontSize: 10),
                textDirection: TextDirection.ltr,
                textWidthBasis: TextWidthBasis.longestLine,
                hyphens: policy,
              ),
            ),
          ),
        ),
      );
      expect(tester.getSize(find.byType(Text)), Size(policy == Hyphens.hidden ? 30 : 40, 20));
    }
  });
}
