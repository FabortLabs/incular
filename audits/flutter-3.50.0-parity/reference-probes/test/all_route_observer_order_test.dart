import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final class Listener with RouteAware {
  Listener(this.name, this.log);
  final String name;
  final List<String> log;
  @override
  void didPush() => log.add('$name push');
  @override
  void didPushNext() => log.add('$name push next');
  @override
  void didPop() => log.add('$name pop');
  @override
  void didPopNext() => log.add('$name pop next');
}

void main() {
  testWidgets(
    'all modal routes uncover the predecessor before notifying the popped route',
    (tester) async {
      final key = GlobalKey<NavigatorState>();
      final observer = RouteObserver<ModalRoute<void>>();
      final log = <String>[];
      final homeListener = Listener('home', log);
      final popupListener = Listener('popup', log);
      late ModalRoute<void> home;
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xffffffff),
          navigatorKey: key,
          navigatorObservers: [observer],
          onGenerateRoute: (_) => PageRouteBuilder<void>(
            transitionDuration: Duration.zero,
            pageBuilder: (context, _, _) {
              home = ModalRoute.of<void>(context)!;
              return const SizedBox.expand();
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      observer.subscribe(homeListener, home);
      final popup = RawDialogRoute<void>(
        transitionDuration: Duration.zero,
        pageBuilder: (_, _, _) => const SizedBox.expand(),
      );
      key.currentState!.push(popup);
      await tester.pumpAndSettle();
      observer.subscribe(popupListener, popup);
      key.currentState!.pop();
      await tester.pumpAndSettle();
      expect(log, [
        'home push',
        'home push next',
        'popup push',
        'home pop next',
        'popup pop',
      ]);
    },
  );
}
