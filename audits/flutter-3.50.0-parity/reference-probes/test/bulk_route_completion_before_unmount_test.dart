import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Route<void> _route(String name) => PageRouteBuilder<void>(
  settings: RouteSettings(name: name),
  pageBuilder: (_, _, _) => Text(name),
);

void main() {
  testWidgets('A bulk push completes results before unmounting the old pages', (
    tester,
  ) async {
    final key = GlobalKey<NavigatorState>();
    final results = <String>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Navigator(key: key, onGenerateRoute: (_) => _route('root')),
      ),
    );
    final nav = key.currentState!;
    for (final name in ['one', 'two', 'three']) {
      nav.push(_route(name)).then((_) => results.add(name));
      await tester.pumpAndSettle();
    }
    expect(results, isEmpty);

    nav.pushAndRemoveUntil(_route('four'), (route) => route.isFirst);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 240));
    expect(results, ['three', 'two', 'one']);
    expect(find.text('one', skipOffstage: false), findsOneWidget);
    expect(find.text('two', skipOffstage: false), findsOneWidget);
    expect(find.text('one'), findsNothing);
    expect(find.text('two'), findsNothing);
    expect(find.text('three'), findsOneWidget);
    expect(find.text('four'), findsOneWidget);

    await tester.pumpAndSettle();
    expect(find.text('one', skipOffstage: false), findsNothing);
    expect(find.text('two', skipOffstage: false), findsNothing);
    expect(find.text('three', skipOffstage: false), findsNothing);
    expect(find.text('root', skipOffstage: false), findsOneWidget);
    expect(find.text('four'), findsOneWidget);
  });
}
