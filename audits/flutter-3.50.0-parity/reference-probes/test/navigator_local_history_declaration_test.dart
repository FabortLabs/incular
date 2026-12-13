import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class LocalHistoryPage extends Page<void> {
  const LocalHistoryPage(this.label, {super.name});
  final String label;

  @override
  Route<void> createRoute(BuildContext context) {
    return PageRouteBuilder<void>(settings: this, pageBuilder: (_, _, _) => Text(label));
  }
}

void main() {
  for (final count in [1, 2]) {
    testWidgets('declarative pop drains $count local entries', (tester) async {
      final navigatorKey = GlobalKey<NavigatorState>();
      final first = LocalHistoryPage('home', name: '/');
      final second = LocalHistoryPage('detail', name: '/detail');
      Widget build(List<Page<void>> pages) {
        return WidgetsApp(
          color: const Color(0xff000000),
          builder: (_, _) => Navigator(key: navigatorKey, pages: pages, onPopPage: (_, _) => false),
        );
      }

      await tester.pumpWidget(build([first, second]));
      final route = ModalRoute.of(tester.element(find.text('detail')))!;
      final removals = <int>[];
      for (var i = 0; i < count; i++) {
        final captured = i;
        route.addLocalHistoryEntry(LocalHistoryEntry(onRemove: () => removals.add(captured)));
      }
      expect(route.willHandlePopInternally, true);

      await tester.pumpWidget(build([first]));
      expect(removals, List<int>.generate(count, (i) => count - i - 1));
      expect(route.isActive, false);
      expect(route.isCurrent, false);
      expect(find.text('home'), findsOneWidget);
      expect(find.text('detail'), findsOneWidget);

      await tester.pumpAndSettle();
      expect(removals, List<int>.generate(count, (i) => count - i - 1));
      expect(find.text('home'), findsOneWidget);
      expect(find.text('detail'), findsNothing);
    });
  }
}
