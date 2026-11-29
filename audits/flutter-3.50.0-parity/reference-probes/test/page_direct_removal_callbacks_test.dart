import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Page extends Page<void> {
  _Page(String name, this.onBuild) : super(key: ValueKey(name), name: name);

  final void Function(Route<void>) onBuild;

  @override
  Route<void> createRoute(BuildContext context) {
    return PageRouteBuilder<void>(
      settings: this,
      pageBuilder: (context, _, _) {
        onBuild(ModalRoute.of<void>(context)!);
        return const SizedBox.expand();
      },
    );
  }
}

void main() {
  for (final bulk in [false, true]) {
    testWidgets('page callback is silent when completing without pop ($bulk)', (
      WidgetTester tester,
    ) async {
      final key = GlobalKey<NavigatorState>();
      final removed = <Page<Object?>>[];
      Route<void>? top;
      await tester.pumpWidget(
        MediaQuery(
          data: MediaQueryData.fromView(tester.view),
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: Navigator(
              key: key,
              pages: <Page<void>>[
                _Page('base', (_) {}),
                _Page('top', (route) => top = route),
              ],
              onDidRemovePage: removed.add,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(top!.isCurrent, isTrue);
      if (bulk) {
        key.currentState!.pushAndRemoveUntil(
          PageRouteBuilder<void>(
            pageBuilder: (_, _, _) => const SizedBox.expand(),
          ),
          (_) => false,
        );
      } else {
        key.currentState!.removeRoute(top!);
      }
      expect(removed, isEmpty);
      await tester.pumpAndSettle();
      expect(top!.isCurrent, isFalse);
      expect(removed, isEmpty);
    });
  }
}
