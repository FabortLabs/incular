import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _DelegatePage extends PageRouteBuilder<void> {
  _DelegatePage({required this.delegatedTransition, required super.pageBuilder})
      : super(
          transitionDuration: const Duration(milliseconds: 100),
          reverseTransitionDuration: const Duration(milliseconds: 100),
        );

  @override
  final DelegatedTransitionBuilder? delegatedTransition;
}

void main() {
  testWidgets('Neutral delegate governs the previous page only while active',
      (tester) async {
    for (final declines in [false, true]) {
      final navigator = GlobalKey<NavigatorState>();
      final outgoing = GlobalKey();
      await tester.pumpWidget(WidgetsApp(
        key: UniqueKey(),
        navigatorKey: navigator,
        color: const Color(0xff000000),
        home: const SizedBox.shrink(),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
      ));

      final first = PageRouteBuilder<void>(
        allowSnapshotting: false,
        pageBuilder: (_, _, _) => SizedBox.expand(key: outgoing),
        transitionsBuilder: (context, animation, secondary, child) =>
            SlideTransition(
          position: secondary.drive(
            Tween<Offset>(begin: Offset.zero, end: const Offset(0, .5)),
          ),
          child: child,
        ),
      );
      navigator.currentState!.push(first);
      await tester.pumpAndSettle();
      final mounted = tester.element(find.byKey(outgoing));

      final List<bool> snapshotting = [];
      Widget? delegate(BuildContext context, Animation<double> animation,
          Animation<double> secondary, bool snapshot, Widget? child) {
        snapshotting.add(snapshot);
        if (declines) {
          return null;
        }
        return SlideTransition(
          position: secondary.drive(
            Tween<Offset>(begin: Offset.zero, end: const Offset(-.5, 0)),
          ),
          child: child,
        );
      }

      navigator.currentState!.push(_DelegatePage(
        delegatedTransition: delegate,
        pageBuilder: (_, _, _) => const SizedBox.shrink(),
      ));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(first.receivedTransition, delegate);
      expect(tester.element(find.byKey(outgoing)), same(mounted));
      expect(tester.getTopLeft(find.byKey(outgoing)),
          declines ? Offset.zero : const Offset(-200, 0));
      expect(snapshotting, isNotEmpty);
      expect(snapshotting.every((value) => !value), isTrue);

      await tester.pumpAndSettle();
      navigator.currentState!.pop();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(tester.getTopLeft(find.byKey(outgoing)),
          declines ? Offset.zero : const Offset(-200, 0));
      await tester.pumpAndSettle();
      expect(tester.element(find.byKey(outgoing)), same(mounted));
      expect(tester.getTopLeft(find.byKey(outgoing)), Offset.zero);
      // The callback is cached after the reverse, but no longer applied.
      expect(first.receivedTransition, delegate);
      navigator.currentState!.push(PageRouteBuilder<void>(
        pageBuilder: (_, _, _) => const SizedBox.shrink(),
      ));
      await tester.pumpAndSettle();
      expect(first.receivedTransition, isNull);
    }
  });
}
