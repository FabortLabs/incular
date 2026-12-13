import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a push and pop before build still fence contacts from the old hit path',
      (WidgetTester tester) async {
    final navigator = GlobalKey<NavigatorState>();
    const left = ValueKey<String>('left');
    const right = ValueKey<String>('right');
    int taps = 0;
    int cancelled = 0;
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: Navigator(
        key: navigator,
        onGenerateRoute: (_) => PageRouteBuilder<void>(
          pageBuilder: (_, _, _) => Align(
            alignment: Alignment.topLeft,
            child: Row(
              children: <Widget>[
                GestureDetector(
                  key: left,
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    navigator.currentState!.push(PageRouteBuilder<void>(
                      pageBuilder: (_, _, _) => const SizedBox.expand(),
                    ));
                    navigator.currentState!.pop();
                  },
                  child: const SizedBox.square(dimension: 80),
                ),
                Listener(
                  key: right,
                  onPointerCancel: (_) => cancelled++,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: () => taps++,
                    child: const SizedBox.square(dimension: 80),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    ));
    final Offset rightPoint = tester.getCenter(find.byKey(right));
    final held = await tester.startGesture(rightPoint, pointer: 23);
    await tester.tap(find.byKey(left), pointer: 1);
    expect(navigator.currentState!.canPop(), isFalse);
    await tester.idle();
    expect(cancelled, 1);
    await held.up();
    await tester.tapAt(rightPoint, pointer: 42);
    expect(taps, 0);
    await tester.pump();
    await tester.tapAt(rightPoint, pointer: 44);
    expect(taps, 1);
  });
}
