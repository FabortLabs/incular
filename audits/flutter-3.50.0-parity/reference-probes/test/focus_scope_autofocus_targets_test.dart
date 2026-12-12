// Authored probe; this is not counted as an upstream test registration.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('autofocus targets the scope, not the first available leaf', (
    WidgetTester tester,
  ) async {
    final scope = FocusScopeNode();
    final ordinary = FocusNode();
    addTearDown(scope.dispose);
    addTearDown(ordinary.dispose);

    await tester.pumpWidget(
      FocusScope(
        node: scope,
        autofocus: true,
        child: Focus(focusNode: ordinary, child: const SizedBox.shrink()),
      ),
    );
    expect(scope.hasPrimaryFocus, isTrue);
    expect(scope.focusedChild, isNull);
    expect(ordinary.hasFocus, isFalse);

    ordinary.requestFocus();
    await tester.pump();
    expect(scope.hasPrimaryFocus, isFalse);
    expect(scope.hasFocus, isTrue);
    expect(ordinary.hasPrimaryFocus, isTrue);
    expect(scope.focusedChild, same(ordinary));
  });

  testWidgets('an explicitly autofocus leaf can take focus within an autofocus scope', (
    WidgetTester tester,
  ) async {
    final scope = FocusScopeNode();
    final first = FocusNode();
    final second = FocusNode();
    addTearDown(scope.dispose);
    addTearDown(first.dispose);
    addTearDown(second.dispose);

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: FocusScope(
          node: scope,
          autofocus: true,
          child: Column(
            children: [
              Focus(focusNode: first, child: const SizedBox.shrink()),
              Focus(focusNode: second, autofocus: true, child: const SizedBox.shrink()),
            ],
          ),
        ),
      ),
    );
    expect(first.hasFocus, isFalse);
    expect(second.hasPrimaryFocus, isTrue);
    expect(scope.focusedChild, same(second));
  });

  testWidgets('an autofocus scope does not need any focusable descendants', (
    WidgetTester tester,
  ) async {
    final scope = FocusScopeNode();
    final leaf = FocusNode();
    addTearDown(scope.dispose);
    addTearDown(leaf.dispose);

    await tester.pumpWidget(
      FocusScope(
        node: scope,
        autofocus: true,
        descendantsAreFocusable: false,
        child: Focus(focusNode: leaf, autofocus: true, child: const SizedBox.shrink()),
      ),
    );
    expect(scope.hasPrimaryFocus, isTrue);
    expect(scope.focusedChild, isNull);
    expect(leaf.hasFocus, isFalse);
  });
}
