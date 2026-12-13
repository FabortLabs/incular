import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Home extends Page<void> {
  const _Home() : super(key: const ValueKey<String>('home'), name: 'home', restorationId: 'home');

  @override
  Route<void> createRoute(BuildContext context) => PageRouteBuilder<void>(
    settings: this,
    transitionDuration: Duration.zero,
    reverseTransitionDuration: Duration.zero,
    pageBuilder: (_, _, _) => const Text('Home'),
  );
}

void main() {
  testWidgets('An initialized empty page checkpoint retires a newer attached route', (WidgetTester tester) async {
    final navigator = GlobalKey<NavigatorState>();
    await tester.pumpWidget(
      RootRestorationScope(
        restorationId: 'app',
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: Navigator(
            key: navigator,
            restorationScopeId: 'nav',
            pages: const <Page<dynamic>>[_Home()],
            onDidRemovePage: (_) {},
            onGenerateRoute: (RouteSettings settings) => PageRouteBuilder<void>(
              settings: settings,
              transitionDuration: Duration.zero,
              reverseTransitionDuration: Duration.zero,
              pageBuilder: (_, _, _) => const Text('Foo'),
            ),
          ),
        ),
      ),
    );
    expect(find.text('Home'), findsOneWidget);
    final TestRestorationData empty = await tester.getRestorationData();
    navigator.currentState!.restorablePushNamed<void>('Foo');
    await tester.pumpAndSettle();
    expect(find.text('Foo'), findsOneWidget);

    await tester.restoreFrom(empty);
    expect(find.text('Foo', skipOffstage: false), findsNothing);
    expect(find.text('Home'), findsOneWidget);
    await tester.restartAndRestore();
    expect(find.text('Foo', skipOffstage: false), findsNothing);
    expect(find.text('Home'), findsOneWidget);
  });
}
