import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Page extends Page<void> {
  _Page(this.label) : super(key: ValueKey(label));
  final String label;

  @override
  Route<void> createRoute(BuildContext context) {
    return PageRouteBuilder<void>(
      settings: this,
      pageBuilder: (_, _, _) => Text(label),
    );
  }
}

void main() {
  testWidgets(
    'A deferred page stays absent through the terminal animation value',
    (WidgetTester tester) async {
      final key = GlobalKey<NavigatorState>();
      Future<void> setPages(List<_Page> pages) => tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Navigator(key: key, pages: pages, onDidRemovePage: (_) {}),
        ),
      );
      final home = _Page('home');
      await setPages([home]);
      await setPages([home, _Page('child1'), _Page('child2')]);
      // Start the controller's frame clock without advancing it.
      await tester.pump();
      void checkPushing() {
        expect(find.text('home'), findsOneWidget);
        expect(find.text('child1', skipOffstage: false), findsNothing);
        expect(find.text('child2'), findsOneWidget);
      }

      checkPushing();
      await tester.pump(const Duration(microseconds: 299999));
      checkPushing();
      await tester.pump(const Duration(microseconds: 1));
      checkPushing();
      await tester.pump(const Duration(microseconds: 1));
      expect(find.text('home'), findsNothing);
      expect(find.text('child1'), findsNothing);
      expect(find.text('child1', skipOffstage: false), findsOneWidget);
      expect(find.text('child2'), findsOneWidget);
      key.currentState!.pop();
      await tester.pumpAndSettle();
      expect(find.text('child1'), findsOneWidget);
    },
  );
}
