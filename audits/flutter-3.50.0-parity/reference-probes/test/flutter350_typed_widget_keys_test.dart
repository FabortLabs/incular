import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Equal numeric values in different key types retain separate rows',
    (tester) async {
      const integer = ValueKey<int>(3);
      const number = ValueKey<num>(3);
      Widget scene(List<Key> keys) => Column(
        children: [
          for (final key in keys) SizedBox(key: key, width: 20, height: 20),
        ],
      );

      await tester.pumpWidget(scene([integer, number]));
      final integerElement = tester.element(find.byKey(integer));
      final numberElement = tester.element(find.byKey(number));
      expect(integerElement, isNot(same(numberElement)));
      expect(tester.getTopLeft(find.byKey(integer)).dy, 0);
      expect(tester.getTopLeft(find.byKey(number)).dy, 20);

      await tester.pumpWidget(scene([number, integer]));
      expect(tester.element(find.byKey(integer)), same(integerElement));
      expect(tester.element(find.byKey(number)), same(numberElement));
      expect(tester.getTopLeft(find.byKey(integer)).dy, 20);
      expect(tester.getTopLeft(find.byKey(number)).dy, 0);
    },
  );
}
