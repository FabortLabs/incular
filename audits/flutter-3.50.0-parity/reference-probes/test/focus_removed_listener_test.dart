import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Removing the entire focus branch stops its callbacks', (
    WidgetTester tester,
  ) async {
    final FocusScopeNode scope = FocusScopeNode();
    final FocusNode child = FocusNode();
    final List<bool> notifications = <bool>[];
    addTearDown(scope.dispose);
    addTearDown(child.dispose);

    await tester.pumpWidget(
      FocusScope(
        node: scope,
        child: Focus(
          focusNode: child,
          onFocusChange: notifications.add,
          child: const SizedBox.shrink(),
        ),
      ),
    );
    child.requestFocus();
    await tester.pump();
    expect(child.hasPrimaryFocus, isTrue);
    expect(scope.focusedChild, same(child));
    expect(notifications, <bool>[true]);

    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
    expect(child.hasPrimaryFocus, isFalse);
    expect(child.parent, isNull);
    expect(scope.descendants, isEmpty);
    expect(scope.focusedChild, isNull);
    expect(notifications, <bool>[true]);
  });
}
