// Compare the driven activity inside the unchanged SDK regression's Foo.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'state_setting_in_scrollables_test.dart' show Foo;

void main() {
  testWidgets('One driven activity survives the state rebuild', (
    WidgetTester tester,
  ) async {
    await tester.pumpWidget(
      const Directionality(textDirection: TextDirection.ltr, child: Foo()),
    );
    final finder = find.byType(Scrollable);
    final mounted = tester.state<ScrollableState>(finder);
    final initial = mounted.position;
    expect(initial.pixels, 0.0);
    expect(initial.maxScrollExtent, 600.0);
    await tester.tap(find.byType(GestureDetector).first);
    await tester.pump();
    expect(tester.state<ScrollableState>(finder), same(mounted));
    expect(mounted.position, same(initial));
    for (var index = 1; index <= 4; index++) {
      await tester.pump(const Duration(milliseconds: 125));
      expect(mounted.position.pixels, 50.0 * index);
    }
    await tester.pumpAndSettle();
    expect(mounted.position.pixels, 200.0);
    expect(mounted.position.isScrollingNotifier.value, isFalse);
  });
}
