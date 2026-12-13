// Authored probe; this is not counted as an upstream test registration.
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const popupKey = ValueKey<String>('hovered popup');
const inside = Offset(400, 300);
const outside = Offset.zero;
const wait = Duration(milliseconds: 700);

Widget tooltipScene({required Duration hoverDelay, required Duration dismissDelay}) {
  return WidgetsApp(
    color: const Color(0xFF000000),
    pageRouteBuilder: <T>(RouteSettings settings, WidgetBuilder builder) =>
        PageRouteBuilder<T>(pageBuilder: (context, _, _) => builder(context)),
    home: Center(
      child: RawTooltip(
        semanticsTooltip: 'hovered popup',
        hoverDelay: hoverDelay,
        dismissDelay: dismissDelay,
        ignorePointer: true,
        tooltipBuilder: (context, animation) =>
            const SizedBox(key: popupKey, width: 70, height: 20),
        child: const SizedBox.square(dimension: 100),
      ),
    ),
  );
}

(TestGesture, TestGesture) mice(WidgetTester tester) {
  TestGesture mouse(int device) => TestGesture(
    dispatcher: tester.sendEventToBinding,
    kind: PointerDeviceKind.mouse,
    pointer: device,
    device: device,
  );
  final first = mouse(1);
  final second = mouse(2);
  addTearDown(first.removePointer);
  addTearDown(second.removePointer);
  return (first, second);
}

void main() {
  testWidgets('second mouse restarts hover wait and the first exit does not cancel it', (
    WidgetTester tester,
  ) async {
    await tester.pumpWidget(tooltipScene(hoverDelay: wait, dismissDelay: Duration.zero));
    final (first, second) = mice(tester);
    await first.moveTo(inside);
    await tester.pump(const Duration(milliseconds: 100));
    await second.moveTo(inside);
    await tester.pump(const Duration(milliseconds: 90));
    await first.moveTo(outside);

    await tester.pump(const Duration(milliseconds: 510));
    expect(find.byKey(popupKey), findsNothing);
    await tester.pump(const Duration(milliseconds: 99));
    expect(find.byKey(popupKey), findsNothing);
    await tester.pump(const Duration(milliseconds: 1));
    expect(find.byKey(popupKey), findsOneWidget);

    await second.moveTo(outside);
    await tester.pumpAndSettle();
    expect(find.byKey(popupKey), findsNothing);

    await first.moveTo(inside);
    await tester.pump(const Duration(milliseconds: 100));
    await second.moveTo(inside);
    await first.moveTo(outside);
    await second.moveTo(outside);
    await tester.pump(wait);
    expect(find.byKey(popupKey), findsNothing);
  });

  for (final dismiss in <Duration>[Duration.zero, const Duration(milliseconds: 100)]) {
    testWidgets('only the final mouse exit dismisses a visible tooltip ($dismiss)', (
      WidgetTester tester,
    ) async {
      await tester.pumpWidget(tooltipScene(hoverDelay: Duration.zero, dismissDelay: dismiss));
      final (first, second) = mice(tester);
      await first.moveTo(inside);
      await tester.pumpAndSettle();
      await second.moveTo(inside);
      await first.moveTo(outside);
      await tester.pump(const Duration(milliseconds: 250));
      await tester.pumpAndSettle();
      expect(find.byKey(popupKey), findsOneWidget);

      await second.moveTo(outside);
      if (dismiss > Duration.zero) {
        await tester.pump(dismiss - const Duration(milliseconds: 1));
        expect(find.byKey(popupKey), findsOneWidget);
        await tester.pump(const Duration(milliseconds: 1));
      }
      await tester.pumpAndSettle();
      expect(find.byKey(popupKey), findsNothing);
    });
  }
}
