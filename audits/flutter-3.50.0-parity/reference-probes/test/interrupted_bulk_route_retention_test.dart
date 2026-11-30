import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Route<void> _route(String name) => PageRouteBuilder<void>(
  settings: RouteSettings(name: name),
  pageBuilder: (_, _, _) => Text(name),
);

void main() {
  for (final presentFirst in [false, true]) {
    testWidgets(
      'Retain bulk-removed widgets after a second push ($presentFirst)',
      (tester) async {
        final key = GlobalKey<NavigatorState>();
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Navigator(key: key, onGenerateRoute: (_) => _route('root')),
          ),
        );
        final nav = key.currentState!;
        for (final page in ['one', 'two', 'three']) {
          nav.push(_route(page));
          await tester.pumpAndSettle();
        }
        nav.pushAndRemoveUntil(_route('four'), (route) => route.isFirst);
        if (presentFirst) {
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 100));
        }
        nav.pushAndRemoveUntil(_route('five'), (route) => route.isFirst);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 120));
        for (final page in ['one', 'two', 'three']) {
          expect(find.text(page, skipOffstage: false), findsOneWidget);
        }
        expect(find.text('one'), findsNothing);
        expect(find.text('two'), findsNothing);
        expect(find.text('five'), findsOneWidget);
        await tester.pumpAndSettle();
        for (final page in ['one', 'two', 'three', 'four']) {
          expect(find.text(page, skipOffstage: false), findsNothing);
        }
        expect(find.text('five'), findsOneWidget);
        expect(find.text('root', skipOffstage: false), findsOneWidget);
      },
    );
  }
}
