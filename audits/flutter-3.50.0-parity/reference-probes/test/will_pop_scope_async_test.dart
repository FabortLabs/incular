import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Route<T> page<T>(Widget child) => PageRouteBuilder<T>(
  transitionDuration: Duration.zero,
  reverseTransitionDuration: Duration.zero,
  pageBuilder: (_, _, _) => child,
);

Future<NavigatorState> mountNavigator(WidgetTester tester) async {
  final key = GlobalKey<NavigatorState>();
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Navigator(
        key: key,
        onGenerateRoute: (_) => page<void>(const Text('Home')),
      ),
    ),
  );
  return key.currentState!;
}

void main() {
  testWidgets('A legacy rejection does not notify the modern PopScope', (
    tester,
  ) async {
    final nav = await mountNavigator(tester);
    final modern = <bool>[];
    var allowLegacy = false;
    unawaited(
      nav.push<void>(
        page<void>(
          WillPopScope(
            onWillPop: () async => allowLegacy,
            child: PopScope<void>(
              canPop: false,
              onPopInvokedWithResult: (didPop, _) => modern.add(didPop),
              child: const Text('Guarded'),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(await nav.maybePop<void>(), true);
    expect(modern, isEmpty);
    allowLegacy = true;
    expect(await nav.maybePop<void>(), true);
    expect(modern, [false]);
    expect(find.text('Guarded'), findsOneWidget);
  });

  testWidgets('Legacy back vetoes are awaited in registration order', (
    tester,
  ) async {
    final nav = await mountNavigator(tester);
    final calls = <String>[];
    var gate = Completer<bool>();
    final result = nav.push<String>(
      page<String>(
        WillPopScope(
          onWillPop: () {
            calls.add('outer');
            return gate.future;
          },
          child: WillPopScope(
            onWillPop: () async {
              calls.add('inner');
              return true;
            },
            child: const Text('Guarded'),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final rejected = nav.maybePop<String>('not delivered');
    await tester.pump();
    expect(calls, ['outer']);
    expect(find.text('Guarded'), findsOneWidget);
    gate.complete(false);
    await tester.pump();
    expect(await rejected, true);
    expect(calls, ['outer']);
    expect(find.text('Guarded'), findsOneWidget);

    gate = Completer<bool>();
    final accepted = nav.maybePop<String>('explicit result');
    await tester.pump();
    expect(calls, ['outer', 'outer']);
    gate.complete(true);
    await tester.pumpAndSettle();
    expect(await accepted, true);
    expect(await result, 'explicit result');
    expect(calls, ['outer', 'outer', 'inner']);
    expect(find.text('Home'), findsOneWidget);
  });

  testWidgets('An old async answer cannot pop a newer route', (tester) async {
    final nav = await mountNavigator(tester);
    final gate = Completer<bool>();
    var calls = 0;
    unawaited(
      nav.push<void>(
        page<void>(
          WillPopScope(
            onWillPop: () {
              calls++;
              return gate.future;
            },
            child: const Text('Guarded'),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final attempt = nav.maybePop<void>();
    await tester.pump();
    expect(calls, 1);
    unawaited(nav.push<void>(page<void>(const Text('New top'))));
    await tester.pumpAndSettle();
    gate.complete(true);
    await tester.pumpAndSettle();
    expect(await attempt, true);
    expect(find.text('New top'), findsOneWidget);
    nav.pop();
    await tester.pumpAndSettle();
    expect(find.text('Guarded'), findsOneWidget);
    nav.pop();
    await tester.pumpAndSettle();
    expect(calls, 1, reason: 'A direct pop does not ask the legacy veto');
    expect(find.text('Home'), findsOneWidget);
  });
}
