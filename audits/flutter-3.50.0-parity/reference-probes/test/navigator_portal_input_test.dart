import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('navigator fences new and held contacts on a departing overlay portal',
      (WidgetTester tester) async {
    final navigator = GlobalKey<NavigatorState>();
    final portal = OverlayPortalController()..show();
    const open = ValueKey<String>('open second');
    const popup = ValueKey<String>('popup');
    int taps = 0;
    int cancelled = 0;
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: Navigator(
        key: navigator,
        onGenerateRoute: (_) => PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => Align(
            alignment: Alignment.topLeft,
            child: OverlayPortal(
              controller: portal,
              child: GestureDetector(
                key: open,
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  navigator.currentState!.pushReplacement(PageRouteBuilder<void>(
                    pageBuilder: (_, _, _) => const SizedBox.expand(),
                  ));
                },
                child: const SizedBox.square(dimension: 60),
              ),
              overlayChildBuilder: (_) => Stack(
                children: <Widget>[
                  Positioned(
                    left: 140,
                    top: 100,
                    child: Listener(
                      key: popup,
                      onPointerCancel: (_) => cancelled++,
                      child: GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onTap: () => taps++,
                        child: const SizedBox.square(dimension: 60),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    ));
    final Offset popupPoint = tester.getCenter(find.byKey(popup));
    await tester.tapAt(popupPoint, pointer: 1);
    expect(taps, 1);
    final held = await tester.startGesture(popupPoint, pointer: 2);
    await tester.tap(find.byKey(open), pointer: 3);
    await tester.idle();
    expect(cancelled, 1);
    await held.up();
    await tester.tapAt(popupPoint, pointer: 4);
    expect(taps, 1);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 150));
    expect(find.byKey(popup, skipOffstage: false), findsOneWidget);
    await tester.tapAt(popupPoint, pointer: 5);
    expect(taps, 1);
    await tester.pumpAndSettle();
    expect(find.byKey(popup, skipOffstage: false), findsNothing);
  });
}
