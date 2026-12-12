import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Center and Align share geometry but have distinct child lifetime',
    (tester) async {
      const key = ValueKey('same-local-child');
      const leaf = SizedBox(key: key, width: 40, height: 20);
      Widget scene(bool center) => Directionality(
        textDirection: TextDirection.ltr,
        child: center
            ? const Center(child: leaf)
            : const Align(alignment: Alignment.center, child: leaf),
      );

      await tester.pumpWidget(scene(true));
      final child = find.byKey(key);
      final first = tester.element(child);
      final bounds = tester.getRect(child);
      expect(bounds, const Rect.fromLTWH(380, 290, 40, 20));

      await tester.pumpWidget(scene(true));
      expect(tester.element(child), same(first));
      await tester.pumpWidget(scene(false));
      final aligned = tester.element(child);
      expect(aligned, isNot(same(first)));
      expect(tester.getRect(child), bounds);
      await tester.pumpWidget(scene(false));
      expect(tester.element(child), same(aligned));
    },
  );
}
