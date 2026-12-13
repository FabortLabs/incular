import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Page extends Page<void> {
  _Page(String label) : super(key: ValueKey(label), name: label);

  @override
  Route<void> createRoute(BuildContext context) => PageRouteBuilder<void>(
    settings: this,
    pageBuilder: (_, _, _) => Text(name!),
  );
}

class _Observer extends NavigatorObserver {
  final events = <String>[];

  void _record(String operation, Route<dynamic> route, Route<dynamic>? previous) {
    events.add('$operation ${route.settings.name} ${previous?.settings.name ?? "-"}');
  }

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    _record('push', route, previousRoute);
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    _record('pop', route, previousRoute);
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    _record('remove', route, previousRoute);
  }

  @override
  void didChangeTop(Route<dynamic> topRoute, Route<dynamic>? previousTopRoute) {
    _record('top', topRoute, previousTopRoute);
  }
}

class _Host {
  _Host(this.tester);

  final WidgetTester tester;
  final navigator = GlobalKey<NavigatorState>();
  final observer = _Observer();

  Future<void> update(List<String> pages) => tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Navigator(
        key: navigator,
        pages: pages.map(_Page.new).toList(),
        observers: [observer],
        onDidRemovePage: (_) {},
      ),
    ),
  );
}

void main() {
  testWidgets('Declarative observers fire before a deferred page is mounted', (tester) async {
    final host = _Host(tester);
    await host.update(['first', 'second', 'third']);
    expect(host.observer.events, [
      'push first -',
      'push second first',
      'push third second',
      'top third -',
    ]);
    host.observer.events.clear();
    await host.update(['fourth', 'fifth']);
    expect(find.text('fourth', skipOffstage: false), findsNothing);
    expect(host.observer.events, [
      'push fourth third',
      'push fifth fourth',
      'remove third -',
      'remove second -',
      'remove first -',
      'top fifth third',
    ]);
    host.observer.events.clear();
    await tester.pumpAndSettle();
    expect(find.text('fourth', skipOffstage: false), findsOneWidget);
    expect(host.observer.events, isEmpty);
  });

  testWidgets('Declarative cohorts report the predecessors in their splice', (tester) async {
    final host = _Host(tester);
    await host.update(['root', 'old low', 'keep', 'old high', 'old top']);
    host.observer.events.clear();
    await host.update(['root', 'new low', 'keep', 'new top']);
    expect(host.observer.events, [
      'push new low old low',
      'push new top old top',
      'remove old top keep',
      'remove old high keep',
      'remove old low root',
      'top new top old top',
    ]);
  });

  testWidgets('A declarative animated pop skips retiring predecessors', (tester) async {
    final host = _Host(tester);
    await host.update(['root', 'middle', 'top']);
    host.observer.events.clear();
    await host.update(['root']);
    expect(host.observer.events, [
      'pop top root',
      'remove middle root',
      'top root top',
    ]);
  });
}
