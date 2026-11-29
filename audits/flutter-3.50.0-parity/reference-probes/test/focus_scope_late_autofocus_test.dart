// Authored probe; this is not an upstream registration.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final outsideIsFocused in [false, true]) {
    testWidgets('enable scope autofocus after mounting (other focus: $outsideIsFocused)', (
      WidgetTester tester,
    ) async {
      final scope = FocusScopeNode();
      final leaf = FocusNode();
      final sibling = FocusNode();
      addTearDown(scope.dispose);
      addTearDown(leaf.dispose);
      addTearDown(sibling.dispose);

      Widget scene(bool autofocus) => Directionality(
        textDirection: TextDirection.ltr,
        child: Column(
          children: [
            FocusScope(
              node: scope,
              autofocus: autofocus,
              child: Focus(focusNode: leaf, child: const SizedBox.shrink()),
            ),
            Focus(focusNode: sibling, child: const SizedBox.shrink()),
          ],
        ),
      );

      await tester.pumpWidget(scene(false));
      if (outsideIsFocused) {
        sibling.requestFocus();
        await tester.pump();
        expect(sibling.hasPrimaryFocus, isTrue);
      }
      expect(scope.hasFocus, isFalse);
      expect(leaf.hasFocus, isFalse);

      await tester.pumpWidget(scene(true));
      expect(scope.hasPrimaryFocus, !outsideIsFocused);
      expect(leaf.hasFocus, isFalse);
      expect(sibling.hasPrimaryFocus, outsideIsFocused);

      if (outsideIsFocused) {
        sibling.unfocus();
        await tester.pump();
        expect(sibling.hasPrimaryFocus, isFalse);
        await tester.pumpWidget(scene(false));
        await tester.pumpWidget(scene(true));
        expect(scope.hasFocus, isFalse);
      }
    });
  }
}
