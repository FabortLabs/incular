import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('outer flight uses the top nested route and outer coordinates', (
    WidgetTester tester,
  ) async {
    final outer = GlobalKey<NavigatorState>();
    final nested = GlobalKey<NavigatorState>();
    final outerController = HeroController();
    final nestedController = HeroController();
    addTearDown(outerController.dispose);
    addTearDown(nestedController.dispose);
    const shuttle = ValueKey<String>('shuttle');

    Widget endpoint(String name, double x, double size) {
      return Stack(children: <Widget>[
        Positioned(
          left: x, top: 25,
          child: Hero(
            tag: 'shared', curve: Curves.linear,
            flightShuttleBuilder: (_, _, _, _, _) => const SizedBox(key: shuttle),
            child: SizedBox(key: ValueKey<String>(name), width: size, height: size),
          ),
        ),
      ]);
    }

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: HeroControllerScope(
          controller: outerController,
          child: Navigator(
            key: outer,
            onGenerateRoute: (_) => PageRouteBuilder<void>(pageBuilder: (_, _, _) => endpoint('root', 15, 200)),
          ),
        ),
      ),
    );

    outer.currentState!.push<void>(
      PageRouteBuilder<void>(pageBuilder: (_, _, _) => Padding(
        padding: const EdgeInsets.only(left: 80),
        child: HeroControllerScope(
          controller: nestedController,
          child: Navigator(
            key: nested,
            initialRoute: '/top',
            onGenerateRoute: (RouteSettings settings) => PageRouteBuilder<void>(
              settings: settings,
              pageBuilder: (_, _, _) => settings.name == '/top'
                ? endpoint('active nested', 120, 100)
                : endpoint('inactive nested', 10, 500),
            ),
          ),
        ),
      )),
    );
    await tester.pump();
    await tester.pump();
    expect(tester.getRect(find.byKey(shuttle)), const Rect.fromLTWH(15, 25, 200, 200));
    await tester.pump(const Duration(milliseconds: 150));
    expect(tester.getRect(find.byKey(shuttle)), const Rect.fromLTWH(107.5, 25, 150, 150));
    await tester.pumpAndSettle();
    expect(find.byKey(shuttle), findsNothing);
    expect(find.byKey(const ValueKey<String>('active nested')), findsOneWidget);
    expect(find.byKey(const ValueKey<String>('inactive nested')), findsNothing);
  });
}
