import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'fallback limits dry layout but does not replace child intrinsics',
    (tester) async {
      await tester.pumpWidget(
        const Center(
          child: LimitedBox(
            maxWidth: 20,
            maxHeight: 30,
            child: SizedBox(width: 100, height: 150),
          ),
        ),
      );
      final limited = tester.renderObject<RenderBox>(find.byType(LimitedBox));
      expect(limited.size, const Size(100, 150));
      expect(limited.getMinIntrinsicWidth(double.infinity), 100);
      expect(limited.getMaxIntrinsicWidth(double.infinity), 100);
      expect(limited.getMinIntrinsicHeight(double.infinity), 150);
      expect(limited.getMaxIntrinsicHeight(double.infinity), 150);
      expect(limited.getDryLayout(const BoxConstraints()), const Size(20, 30));
      expect(
        limited.getDryLayout(const BoxConstraints(maxWidth: 25, maxHeight: 35)),
        const Size(25, 35),
      );
      expect(
        limited.getDryLayout(const BoxConstraints(minWidth: 40, minHeight: 50)),
        const Size(40, 50),
      );
      expect(limited.size, const Size(100, 150));
    },
  );
}
