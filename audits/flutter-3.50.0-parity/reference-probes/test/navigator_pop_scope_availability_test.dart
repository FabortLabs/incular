import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('A mounted PopScope changes availability without changing the stack',
      (tester) async {
    final values = <bool>[];
    final key = GlobalKey<NavigatorState>();
    final canPop = ValueNotifier(true);
    addTearDown(canPop.dispose);
    await tester.pumpWidget(NotificationListener<NavigationNotification>(
      onNotification: (event) {
        values.add(event.canHandlePop);
        return true;
      },
      child: Directionality(
        textDirection: TextDirection.ltr,
        child: Navigator(
          key: key,
          onGenerateRoute: (settings) => PageRouteBuilder<void>(
            settings: settings,
            pageBuilder: (context, _, _) => ValueListenableBuilder<bool>(
              valueListenable: canPop,
              builder: (context, value, _) => PopScope(
                canPop: value,
                child: const SizedBox.shrink(),
              ),
            ),
          ),
        ),
      ),
    ));
    await tester.pumpAndSettle();
    final initial = values.length;
    expect(initial, greaterThan(0));
    expect(values.last, isFalse);

    canPop.value = false;
    await tester.pump();
    expect(values.sublist(initial), [true]);
    expect(await key.currentState!.maybePop(), isTrue);

    canPop.value = true;
    await tester.pump();
    expect(values.sublist(initial), [true, false]);
    expect(await key.currentState!.maybePop(), isFalse);
  });
}
