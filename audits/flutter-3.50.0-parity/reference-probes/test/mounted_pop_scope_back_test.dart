import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('mounted route vetoes system Back and reports accepted pops', (
    WidgetTester tester,
  ) async {
    final GlobalKey<NavigatorState> navigator = GlobalKey<NavigatorState>();
    final List<bool> invocations = <bool>[];
    final ValueNotifier<bool> allowed = ValueNotifier<bool>(false);
    addTearDown(allowed.dispose);
    Widget guard(Widget child) => ValueListenableBuilder<bool>(
      valueListenable: allowed,
      builder: (_, bool canPop, _) => PopScope<Object?>(
        canPop: canPop,
        onPopInvokedWithResult: (bool popped, Object? _) => invocations.add(popped),
        child: child,
      ),
    );

    await tester.pumpWidget(
      WidgetsApp(
        color: const Color(0xFF000000),
        navigatorKey: navigator,
        pageRouteBuilder: <T>(RouteSettings settings, WidgetBuilder builder) =>
            PageRouteBuilder<T>(
              settings: settings,
              pageBuilder: (_, _, _) => Builder(builder: builder),
            ),
        home: guard(
          Navigator(
            onGenerateRoute: (_) => PageRouteBuilder<void>(
              pageBuilder: (_, _, _) => const Text('inner root'),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('inner root'), findsOneWidget);
    expect(await tester.binding.handlePopRoute(), isTrue);
    expect(invocations, <bool>[false]);

    allowed.value = true;
    await tester.pumpAndSettle();
    expect(await tester.binding.handlePopRoute(), isFalse);
    expect(find.text('inner root'), findsOneWidget);
    invocations.clear();
    allowed.value = false;

    navigator.currentState!.push(
      PageRouteBuilder<void>(
        pageBuilder: (_, _, _) => guard(const Text('detail')),
      ),
    );
    await tester.pumpAndSettle();
    expect(await tester.binding.handlePopRoute(), isTrue);
    expect(invocations, <bool>[false]);
    expect(find.text('detail'), findsOneWidget);

    allowed.value = true;
    await tester.pumpAndSettle();
    expect(await tester.binding.handlePopRoute(), isTrue);
    expect(invocations, <bool>[false, true]);
    await tester.pumpAndSettle();
    expect(find.text('inner root'), findsOneWidget);
  });
}
