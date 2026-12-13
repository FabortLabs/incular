import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a global child survives Visibility changing retention wrappers',
    (tester) async {
      final key = GlobalKey();
      final child = SizedBox.square(key: key, dimension: 12);
      Widget scene(int variant) => switch (variant) {
        0 => Visibility(child: child),
        1 => Visibility.maintain(child: child),
        2 => Visibility(
          maintainState: true,
          maintainAnimation: true,
          child: child,
        ),
        _ => Visibility(visible: false, child: child),
      };
      final finder = find.byKey(key, skipOffstage: false);
      await tester.pumpWidget(scene(0));
      final original = tester.element(finder);
      for (final variant in [1, 2, 0]) {
        await tester.pumpWidget(scene(variant));
        expect(tester.element(finder), same(original));
      }
      await tester.pumpWidget(scene(3));
      expect(finder, findsNothing);
      await tester.pumpWidget(scene(0));
      expect(tester.element(finder), isNot(same(original)));
    },
  );
}
