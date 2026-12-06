import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final animated in [false, true]) {
    testWidgets(
      'A stable barrier release waits for the legacy veto, animated=$animated',
      (tester) async {
        final navigatorKey = GlobalKey<NavigatorState>();
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Navigator(
              key: navigatorKey,
              onGenerateRoute: (_) => PageRouteBuilder<void>(
                pageBuilder: (_, _, _) => const Text('Home'),
                transitionDuration: Duration.zero,
              ),
            ),
          ),
        );
        var gate = Completer<bool>();
        var calls = 0;
        const barrierKey = ValueKey('barrier');
        unawaited(
          navigatorKey.currentState!.push<void>(
            PageRouteBuilder<void>(
              transitionDuration: Duration.zero,
              reverseTransitionDuration: Duration.zero,
              pageBuilder: (_, _, _) => Stack(
                children: [
                  if (animated)
                    const AnimatedModalBarrier(
                      key: barrierKey,
                      color: AlwaysStoppedAnimation<Color?>(null),
                    )
                  else
                    const ModalBarrier(key: barrierKey),
                  WillPopScope(
                    onWillPop: () {
                      calls++;
                      return gate.future;
                    },
                    child: const SizedBox.shrink(),
                  ),
                ],
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        for (final allow in [false, true]) {
          final before = calls;
          final pointer = await tester.startGesture(
            tester.getCenter(find.byKey(barrierKey)),
          );
          await tester.pump();
          expect(calls, before);
          await pointer.up();
          await tester.pump();
          expect(calls, before + 1);
          expect(find.byKey(barrierKey), findsOneWidget);
          gate.complete(allow);
          await tester.pumpAndSettle();
          expect(find.byKey(barrierKey), allow ? findsNothing : findsOneWidget);
          gate = Completer<bool>();
        }
        expect(find.text('Home'), findsOneWidget);
      },
    );
  }
}
