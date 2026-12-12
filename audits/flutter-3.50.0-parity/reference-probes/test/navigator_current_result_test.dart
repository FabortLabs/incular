import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class ResultPage extends PageRouteBuilder<String> {
  ResultPage(this.fallback)
    : super(
        transitionDuration: Duration.zero,
        reverseTransitionDuration: Duration.zero,
        pageBuilder: (_, _, _) => const Text('route supplying a result'),
      );

  final String? Function() fallback;

  @override
  String? get currentResult => fallback();
}

void main() {
  for (final method in ['pop', 'remove', 'explicit', 'local first', 'null']) {
    testWidgets('current result with $method', (tester) async {
      final key = GlobalKey<NavigatorState>();
      await tester.pumpWidget(
        WidgetsApp(
          navigatorKey: key,
          color: const Color(0xff000000),
          onGenerateRoute: (settings) => PageRouteBuilder<void>(
            settings: settings,
            transitionDuration: Duration.zero,
            pageBuilder: (_, _, _) => const Text('home'),
          ),
        ),
      );
      final navigator = key.currentState!;
      String? fallback = 'initial';
      var reads = 0;
      final route = ResultPage(() {
        reads++;
        return fallback;
      });
      var completed = false;
      final pending = navigator.push<String>(route).then((value) {
        completed = true;
        return value;
      });
      await tester.pumpAndSettle();
      expect(find.text('route supplying a result'), findsOneWidget);
      expect(reads, 0);
      fallback = method == 'null' ? null : 'updated';

      if (method == 'local first') {
        route.addLocalHistoryEntry(LocalHistoryEntry());
        navigator.pop();
        await tester.pumpAndSettle();
        expect(route.isCurrent, true);
        expect(completed, false);
        expect(reads, 0);
        fallback = 'after local back';
      }

      if (method == 'remove') {
        navigator.removeRoute(route);
      } else if (method == 'explicit') {
        navigator.pop('explicit');
      } else {
        navigator.pop();
      }
      expect(await pending, method == 'explicit' ? 'explicit' : fallback);
      expect(completed, true);
      expect(reads, method == 'explicit' ? 0 : 1);
    });
  }
}
