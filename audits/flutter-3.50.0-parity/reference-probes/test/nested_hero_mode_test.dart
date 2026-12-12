import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an enabled inner HeroMode cannot undo an outer disabled subtree', (
    WidgetTester tester,
  ) async {
    final nav = GlobalKey<NavigatorState>();
    final controller = HeroController();
    addTearDown(controller.dispose);
    const shuttle = ValueKey<String>('flight shuttle');

    Widget endpoint(String name, double size) {
      return Align(
        alignment: Alignment.topLeft,
        child: Hero(
          tag: 'same',
          flightShuttleBuilder: (_, _, _, _, _) => const SizedBox(key: shuttle),
          child: SizedBox(key: ValueKey<String>(name), width: size, height: size),
        ),
      );
    }

    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: HeroControllerScope(
          controller: controller,
          child: Navigator(
            key: nav,
            onGenerateRoute: (_) => PageRouteBuilder<void>(
              pageBuilder: (_, _, _) => HeroMode(
                enabled: false,
                child: HeroMode(child: endpoint('source', 100)),
              ),
            ),
          ),
        ),
      ),
    );
    nav.currentState!.push<void>(
      PageRouteBuilder<void>(pageBuilder: (_, _, _) => endpoint('destination', 150)),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 20));
    expect(find.byKey(shuttle), findsNothing);
    expect(find.byKey(const ValueKey<String>('source')), findsOneWidget);
    expect(find.byKey(const ValueKey<String>('destination')), findsOneWidget);
    await tester.pumpAndSettle();
    expect(find.byKey(shuttle), findsNothing);
    expect(find.byKey(const ValueKey<String>('destination')), findsOneWidget);
  });
}
