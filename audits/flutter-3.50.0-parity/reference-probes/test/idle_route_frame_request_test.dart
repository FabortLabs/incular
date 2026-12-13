import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Animated route push and pop wake an idle frame driver', (
    WidgetTester tester,
  ) async {
    await tester.pumpWidget(
      TestWidgetsApp(
        home: const SizedBox.expand(),
        routes: <String, WidgetBuilder>{'/next': (_) => const Text('next')},
      ),
    );
    await tester.pumpAndSettle();
    final NavigatorState navigator = tester.state<NavigatorState>(
      find.byType(Navigator),
    );
    expect(tester.binding.hasScheduledFrame, isFalse);
    expect(tester.binding.transientCallbackCount, 0);

    navigator.pushNamed('/next');
    expect(tester.binding.hasScheduledFrame, isTrue);
    expect(tester.binding.transientCallbackCount, 1);
    await tester.pumpAndSettle();
    expect(find.text('next'), findsOneWidget);
    expect(tester.binding.hasScheduledFrame, isFalse);

    navigator.pop();
    expect(tester.binding.hasScheduledFrame, isTrue);
    expect(tester.binding.transientCallbackCount, 1);
    await tester.pumpAndSettle();
    expect(find.text('next'), findsNothing);
    expect(tester.binding.hasScheduledFrame, isFalse);
  });
}
